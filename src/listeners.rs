//! Mirrors approvals' outcome onto the request status (the PHP `SyncRequestStatusFromApproval`).

use approvals_for_rust_laravel::events::ApprovalRequestResolved;
use approvals_for_rust_laravel::{Approval, ApprovalStatus};
use laravel::event::{Event, listener};
use laravel::model::Model;

use crate::enums::Status;
use crate::error::{RequestsError, framework};
use crate::models::Request;
use crate::support::writer::{self, Move};

/// When an approval round on a request resolves, moves the request (approved, rejected,
/// cancelled, expired) and fires the requests events, so the event surface is the same however
/// the decision arrived: quorum reached, a direct approvals decision, a staged pipeline clearing,
/// a lapsed round. Pending rounds, rounds about anything but a request, a request already on the
/// outcome, a closed request and a move the enforced graph forbids are left alone. A rejection
/// names the latest rejecting actor.
///
/// Runs where approvals dispatches the event: inside its transaction, as in the PHP twin, so a
/// failure here rolls the decision back too. The move is checked and written on the request's
/// locked row, so a cancel or expiry that landed since stays.
#[listener]
pub async fn sync_request_status_from_approval(event: Event<ApprovalRequestResolved>) -> laravel::Result<()> {
    sync(&event).await.map_err(framework)
}

async fn sync(event: &ApprovalRequestResolved) -> Result<(), RequestsError> {
    let round = &event.request;
    if round.subject_type.as_deref() != Some(Request::META.morph) {
        return Ok(());
    }
    let target = match round.status {
        ApprovalStatus::Approved => Status::Approved,
        ApprovalStatus::Rejected => Status::Rejected,
        ApprovalStatus::Cancelled => Status::Cancelled,
        ApprovalStatus::Expired => Status::Expired,
        ApprovalStatus::Pending => return Ok(()),
    };
    let Some(id) = round.subject_id else {
        return Ok(());
    };
    let Some(mut request) = Request::query().filter(Request::kept()).find(id).await? else {
        return Ok(());
    };
    if request.status == target {
        return Ok(());
    }
    let step = Move {
        strict: false,
        ..Move::to(target)
    };
    if !writer::apply(&mut request, step).await? {
        return Ok(());
    }
    let rejected_by = if target == Status::Rejected {
        round
            .decisions()
            .filter(Approval::status.eq(ApprovalStatus::Rejected))
            .order_by(Approval::id.desc())
            .first()
            .await?
            .map(|decision| decision.actor())
    } else {
        None
    };
    writer::announce(&request, rejected_by).await
}
