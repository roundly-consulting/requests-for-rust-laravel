//! The lifecycle guard (the PHP `StatusGuard`): the graph on [`Status`], and the rule that keeps
//! a closed request closed whether or not the graph is enforced.

use crate::enums::Status;
use crate::error::RequestsError;

/// Whether the graph allows `from` → `to`. Staying on the same status is allowed.
#[must_use]
pub fn allows(from: Status, to: Status) -> bool {
    from == to || from.can_transition_to(to)
}

/// Whether a request on `from` is closed to a move to `to`, whatever
/// `REQUESTS_ENFORCE_TRANSITIONS` says: a cancelled request is final, an expired one can only be
/// reopened (moved back to `New`). Staying on the same status is not a move.
#[must_use]
pub fn closes(from: Status, to: Status) -> bool {
    if from == to {
        return false;
    }
    match from {
        Status::Cancelled => true,
        Status::Expired => to != Status::New,
        Status::New | Status::Approved | Status::Rejected => false,
    }
}

/// Refuses a move the graph forbids.
///
/// # Errors
///
/// [`RequestsError::InvalidStatusTransition`].
pub fn assert_allowed(from: Status, to: Status) -> Result<(), RequestsError> {
    if allows(from, to) {
        Ok(())
    } else {
        Err(RequestsError::InvalidStatusTransition { from, to })
    }
}

/// Refuses a move out of a closed status.
///
/// # Errors
///
/// [`RequestsError::AlreadyResolved`].
pub fn assert_not_closed(from: Status, to: Status) -> Result<(), RequestsError> {
    if closes(from, to) {
        Err(RequestsError::AlreadyResolved { status: from })
    } else {
        Ok(())
    }
}
