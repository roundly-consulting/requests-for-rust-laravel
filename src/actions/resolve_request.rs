use approvals_for_rust_laravel::{ApprovalRequest, ApprovalStatus, Approve, Cancel, Reject, approvals};
use laravel::model::update;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::actions::expire_overdue_request::ExpireOverdueRequest;
use crate::actions::restart_approval_round::RestartApprovalRound;
use crate::actions::{CancelRequest, ExpireRequest};
use crate::config::RequestsConfig;
use crate::enums::Status;
use crate::error::RequestsError;
use crate::events::{ApprovalRecorded, ApprovalRevoked, RequestStatusChanged};
use crate::models::Request;
use crate::support::draft::default_expiry;
use crate::support::{gate, guard, writer};

/// Records an actor's decision through approvals (the PHP `ResolveRequest`): approve, reject, or
/// reopen (`New`). With an open approval round the engine's rule decides when the bar is met and
/// the approvals listener moves the request; without one (no declared approvers) the decision
/// resolves the request at once. `Cancelled` and `Expired` are lifecycle moves, not decisions:
/// they run [`CancelRequest`] and [`ExpireRequest`].
#[derive(Debug, Clone, Copy, Default)]
pub struct ResolveRequest;

impl ResolveRequest {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// Moves `request` towards `status` on `actor`'s decision; the request as stored now.
    ///
    /// A request past its deadline is not decided: it is expired on the spot (as the sweep would)
    /// and the decision refused. Reopening is a lifecycle move too: the package doesn't require
    /// the actor to be one of the round's approvers (authorize who may reopen in your app), but
    /// asks approvals' decision gate when `APPROVALS_AUTHORIZATION` is on. The actor's own live
    /// decision is withdrawn, and a finished round is replaced by a fresh one with the same
    /// approvers.
    ///
    /// # Errors
    ///
    /// [`RequestsError::AlreadyResolved`] for a closed request or a finished round,
    /// [`RequestsError::InvalidStatusTransition`] for a move the enforced graph forbids,
    /// [`RequestsError::ApproverMissing`] when a reopen can't replay its round, and approvals'
    /// refusals (an outsider deciding, the gate) as [`RequestsError::Approvals`].
    pub async fn execute(
        &self,
        request: &Request,
        actor: &ModelRef,
        status: Status,
        reason: Option<String>,
    ) -> Result<Request, RequestsError> {
        match status {
            Status::Cancelled => return CancelRequest.execute(request).await,
            Status::Expired => return ExpireRequest.execute(request).await,
            Status::New | Status::Approved | Status::Rejected => {}
        }
        let mut request = request.clone();
        if status != Status::New && request.is_expired() {
            ExpireOverdueRequest.execute(&mut request).await?;
        }
        guard::assert_not_closed(request.status, status)?;
        if RequestsConfig::current().enforcing() {
            guard::assert_allowed(request.status, status)?;
        }
        match status {
            Status::Approved => approve(request, actor, reason).await,
            Status::Rejected => reject(request, actor, reason).await,
            _ => reopen(request, actor, reason).await,
        }
    }
}

async fn approve(mut request: Request, actor: &ModelRef, reason: Option<String>) -> Result<Request, RequestsError> {
    if !has_open_round(&request).await? {
        let approved = decide_alone(&mut request, actor, reason, Status::Approved).await?;
        ApprovalRecorded {
            request: request.clone(),
            actor: actor.clone(),
        }
        .dispatch()
        .await?;
        if approved {
            writer::announce(&request, None).await?;
        }
        return Ok(request);
    }
    decide(&request, actor, reason, Status::Approved).await?;
    ApprovalRecorded {
        request: request.clone(),
        actor: actor.clone(),
    }
    .dispatch()
    .await?;
    // The engine resolved (or held) the request; the approvals listener owns the status.
    fresh(&request).await
}

async fn reject(mut request: Request, actor: &ModelRef, reason: Option<String>) -> Result<Request, RequestsError> {
    if !has_open_round(&request).await? {
        // Written first, as the approvals listener does, so RequestRejected's listeners see the
        // rejection they are told about.
        if decide_alone(&mut request, actor, reason, Status::Rejected).await? {
            writer::announce(&request, Some(actor.clone())).await?;
        }
        return Ok(request);
    }
    decide(&request, actor, reason, Status::Rejected).await?;
    fresh(&request).await
}

/// Decides a request that has no approval round: the decision resolves it at once. The row is
/// locked first and the checks run on the status it holds, so a copy loaded before a cancel (or
/// another decision) can neither record a decision nor move the status. Repeating the request's
/// current outcome records the decision and moves nothing. Whether the status changed.
async fn decide_alone(
    request: &mut Request,
    actor: &ModelRef,
    reason: Option<String>,
    to: Status,
) -> Result<bool, RequestsError> {
    writer::locked(request, async |from, working| {
        let moves = writer::permits(from, to, true)?;
        decide(working, actor, reason.clone(), to).await?;
        if moves {
            writer::write(working, to).await?;
        }
        Ok(moves)
    })
    .await
}

/// Moves the request back to `New`. While its decisions still count (no round, or a round still
/// open) the actor's decision is withdrawn; once the round is over approvals refuses that
/// withdrawal, and a fresh round opens instead. All as one unit under the row lock, so a round
/// that can't reopen leaves the request as it was and a stale copy can't reopen a request closed
/// since it was loaded. A request moved back whose deadline already passed gets a fresh one
/// (`REQUESTS_DEFAULT_TTL`) or none.
async fn reopen(mut request: Request, actor: &ModelRef, reason: Option<String>) -> Result<Request, RequestsError> {
    // Reopening changes the outcome as much as a decision does, and approvals' gate is otherwise
    // reached only through the withdrawal below, which a closed round skips.
    gate::authorize(actor, &request.model_ref()).await?;
    let (status_changed, withdrawn, reopened) = writer::locked(&mut request, async |from, working| {
        let moves = writer::permits(from, Status::New, true)?;
        let mut withdrawn = false;
        if accepts_decisions(working).await? {
            let mut cancel = Cancel::new(working.model_ref(), actor.clone());
            cancel.reason.clone_from(&reason);
            withdrawn = approvals().await?.cancel(cancel).await?.is_some();
        }
        if moves {
            // A deadline that already passed would leave the reopened request expired at once,
            // and the next sweep would close it again: it restarts instead.
            if working
                .expires_at
                .is_some_and(|expires_at| expires_at < laravel::now().timestamp())
            {
                let restarted = default_expiry(&RequestsConfig::current());
                update!(working {
                    status: Status::New,
                    expires_at: restarted,
                })
                .await?;
            } else {
                writer::write(working, Status::New).await?;
            }
        }
        let reopened = RestartApprovalRound.execute(working).await?.is_some();
        Ok((moves, withdrawn, reopened))
    })
    .await?;
    // ApprovalRevoked is the reopen signal: the actor's decision was withdrawn, or the request
    // moved back to New (a finished round's decisions stay where they are). A reopen that changed
    // nothing announces nothing.
    if withdrawn || status_changed || reopened {
        ApprovalRevoked {
            request: request.clone(),
            actor: actor.clone(),
        }
        .dispatch()
        .await?;
    }
    if status_changed {
        RequestStatusChanged {
            request: request.clone(),
        }
        .dispatch()
        .await?;
    }
    Ok(request)
}

/// Records `actor`'s approval or rejection through approvals.
async fn decide(request: &Request, actor: &ModelRef, reason: Option<String>, to: Status) -> Result<(), RequestsError> {
    let api = approvals().await?;
    if to == Status::Approved {
        let mut input = Approve::new(request.model_ref(), actor.clone());
        input.reason = reason;
        api.approve(input).await?;
    } else {
        let mut input = Reject::new(request.model_ref(), actor.clone());
        input.reason = reason;
        api.reject(input).await?;
    }
    Ok(())
}

/// Whether the request is decided through an approval round. Once its latest round is over a
/// decision would count towards nothing, so it is refused until the request is reopened.
async fn has_open_round(request: &Request) -> Result<bool, RequestsError> {
    if !has_rounds(request).await? {
        return Ok(false);
    }
    if !has_pending_round(request).await? {
        return Err(RequestsError::AlreadyResolved { status: request.status });
    }
    Ok(true)
}

/// Whether a decision on the request still counts: it has no round (decisions stand alone) or a
/// round is still pending.
async fn accepts_decisions(request: &Request) -> Result<bool, RequestsError> {
    Ok(!has_rounds(request).await? || has_pending_round(request).await?)
}

async fn has_rounds(request: &Request) -> Result<bool, RequestsError> {
    Ok(ApprovalRequest::query()
        .filter(ApprovalRequest::of(&request.model_ref()))
        .filter(ApprovalRequest::kept())
        .exists()
        .await?)
}

async fn has_pending_round(request: &Request) -> Result<bool, RequestsError> {
    Ok(ApprovalRequest::query()
        .filter(ApprovalRequest::of(&request.model_ref()))
        .filter(ApprovalRequest::kept())
        .filter(ApprovalRequest::status.eq(ApprovalStatus::Pending))
        .exists()
        .await?)
}

/// The request as stored now (the approvals listener may have moved it).
async fn fresh(request: &Request) -> Result<Request, RequestsError> {
    Request::query()
        .find(request.id)
        .await?
        .ok_or(RequestsError::MissingRequest(request.id))
}
