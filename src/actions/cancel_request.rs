use approvals_for_rust_laravel::ApprovalStatus;

use crate::enums::Status;
use crate::error::RequestsError;
use crate::models::Request;
use crate::support::writer::{self, Move};

/// Cancels a request and closes its open approval round, so no later decision can resolve it
/// (the PHP `CancelRequest`).
///
/// The checks run on the stored status, under the row lock: a cancelled request is left as it is
/// (nothing announced again), an expired one stays closed, and with `REQUESTS_ENFORCE_TRANSITIONS`
/// on the lifecycle graph decides.
#[derive(Debug, Clone, Copy, Default)]
pub struct CancelRequest;

impl CancelRequest {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// Cancels `request`; the request as stored now.
    ///
    /// # Errors
    ///
    /// [`RequestsError::AlreadyResolved`] for an expired request,
    /// [`RequestsError::InvalidStatusTransition`] for a move the enforced graph forbids,
    /// [`RequestsError::MissingRequest`] for one no longer stored.
    pub async fn execute(&self, request: &Request) -> Result<Request, RequestsError> {
        let mut request = request.clone();
        let step = Move {
            close_round: Some(ApprovalStatus::Cancelled),
            ..Move::to(Status::Cancelled)
        };
        if writer::apply(&mut request, step).await? {
            writer::announce(&request, None).await?;
        }
        Ok(request)
    }
}
