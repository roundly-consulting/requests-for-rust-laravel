//! The one way the package writes a request's status (the PHP `StatusWriter`).
//!
//! The row is re-read `FOR UPDATE` inside a transaction, and every check (no move, closed, the
//! enforced graph) runs on the status it holds then, never on the caller's copy, which a
//! concurrent decision, cancel or sweep may have overtaken. The caller announces the move after
//! the transaction, and only when the status really changed.

use approvals_for_rust_laravel::{ApprovalStatus, Close, approvals};
use laravel::model::update;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::config::RequestsConfig;
use crate::enums::Status;
use crate::error::RequestsError;
use crate::events::{RequestCancelled, RequestExpired, RequestRejected, RequestStatusChanged};
use crate::models::Request;
use crate::support::{committed, guard};

/// How many times a status write runs before a deadlock is returned. Approvals locks a round
/// before its request (a deciding approval's listener) while the writer locks the request before
/// its round (a cancel or an expiry closing it), so the two can deadlock on a server database:
/// the loser runs again, as approvals' own writes do.
const ATTEMPTS: u32 = 3;

/// Runs `work` in a transaction that holds the lock on the request's row, given the locked
/// status. The request's status and expiry are brought up to date from the locked row first;
/// once the work succeeds the caller's copy is the working copy. A deadlock runs it again from
/// the start, and a failure after the commit (a host listener) is reported, not returned.
pub(crate) async fn locked<T: Send>(
    request: &mut Request,
    work: impl AsyncFnOnce(Status, &mut Request) -> Result<T, RequestsError> + Clone + Send,
) -> Result<T, RequestsError> {
    let base: &Request = request;
    let (result, working) = committed::transaction(ATTEMPTS, async move || {
        let mut working = base.clone();
        let from = lock(&mut working).await?;
        let result = work(from, &mut working).await?;
        Ok((result, working))
    })
    .await?;
    *request = working;
    Ok(result)
}

/// A move [`apply`] makes under the lock.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Move {
    /// The status to move to.
    pub(crate) to: Status,
    /// Refuse a forbidden move with an error (else skip it).
    pub(crate) strict: bool,
    /// Move only a request still open and past its deadline on the locked row.
    pub(crate) only_if_overdue: bool,
    /// Close the request's open approval round as this, in the same unit.
    pub(crate) close_round: Option<ApprovalStatus>,
}

impl Move {
    /// A strict move to `to`.
    pub(crate) fn to(to: Status) -> Self {
        Self {
            to,
            strict: true,
            only_if_overdue: false,
            close_round: None,
        }
    }
}

/// Moves the request under the lock. Holding `to` already is no move; a move the request is
/// closed to, or one the enforced graph forbids, fails when strict and is skipped otherwise.
/// Returns whether the status changed.
pub(crate) async fn apply(request: &mut Request, step: Move) -> Result<bool, RequestsError> {
    locked(request, async |from, working| {
        if step.only_if_overdue && !working.is_expired() {
            return Ok(false);
        }
        if !permits(from, step.to, step.strict)? {
            return Ok(false);
        }
        write(working, step.to).await?;
        if let Some(outcome) = step.close_round {
            close_round(working, outcome).await?;
        }
        Ok(true)
    })
    .await
}

/// Whether a request on `from` is to move to `to`: not when it holds `to` already, nor when it is
/// closed to the move or the enforced graph forbids it, each of which fails instead when strict.
pub(crate) fn permits(from: Status, to: Status, strict: bool) -> Result<bool, RequestsError> {
    if from == to {
        return Ok(false);
    }
    if guard::closes(from, to) {
        return if strict {
            Err(RequestsError::AlreadyResolved { status: from })
        } else {
            Ok(false)
        };
    }
    if RequestsConfig::current().enforcing() && !guard::allows(from, to) {
        return if strict {
            Err(RequestsError::InvalidStatusTransition { from, to })
        } else {
            Ok(false)
        };
    }
    Ok(true)
}

/// Writes the status. Call it inside [`locked`], once [`permits`] allowed it.
pub(crate) async fn write(request: &mut Request, to: Status) -> Result<(), RequestsError> {
    update!(request { status: to }).await?;
    Ok(())
}

/// Closes the request's open approval round from outside (approvals' `close`), so a late decision
/// can't resolve it and pull the request back. A round a decision resolved first keeps its
/// outcome; one already past its own expiry closes as expired.
pub(crate) async fn close_round(request: &Request, outcome: ApprovalStatus) -> Result<u64, RequestsError> {
    Ok(approvals()
        .await?
        .close(Close::new(request.model_ref()).outcome(outcome))
        .await?)
}

/// Announces the status the request just moved to: `RequestStatusChanged`, then that status's own
/// event (`RequestRejected` when the rejecting actor is known, `RequestExpired`,
/// `RequestCancelled`).
pub(crate) async fn announce(request: &Request, rejected_by: Option<ModelRef>) -> Result<(), RequestsError> {
    RequestStatusChanged {
        request: request.clone(),
    }
    .dispatch()
    .await?;
    match request.status {
        Status::Rejected => {
            if let Some(actor) = rejected_by {
                RequestRejected {
                    request: request.clone(),
                    actor,
                }
                .dispatch()
                .await?;
            }
        }
        Status::Expired => {
            RequestExpired {
                request: request.clone(),
            }
            .dispatch()
            .await?;
        }
        Status::Cancelled => {
            RequestCancelled {
                request: request.clone(),
            }
            .dispatch()
            .await?;
        }
        Status::New | Status::Approved => {}
    }
    Ok(())
}

/// Locks the request's row and brings the status and expiry up to date from it. A trashed row is
/// still found, as the PHP twin's scope-less read.
async fn lock(request: &mut Request) -> Result<Status, RequestsError> {
    let stored = Request::query()
        .filter(Request::id.eq(request.id))
        .lock_for_update()
        .first()
        .await?
        .ok_or(RequestsError::MissingRequest(request.id))?;
    request.status = stored.status;
    request.expires_at = stored.expires_at;
    Ok(stored.status)
}
