use approvals_for_rust_laravel::ApprovalStatus;

use crate::enums::Status;
use crate::error::RequestsError;
use crate::models::Request;
use crate::support::writer::{self, Move};

/// Expires a request because its deadline passed, only if on its locked row it is still open and
/// past due (the PHP `ExpireOverdueRequest`). A request decided, cancelled, expired or given a new
/// deadline since the caller loaded it is left alone. The sweep and an overdue decision use it.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ExpireOverdueRequest;

impl ExpireOverdueRequest {
    /// Whether this call expired `request` (brought up to date either way).
    pub(crate) async fn execute(self, request: &mut Request) -> Result<bool, RequestsError> {
        let step = Move {
            strict: false,
            only_if_overdue: true,
            close_round: Some(ApprovalStatus::Expired),
            ..Move::to(Status::Expired)
        };
        let expired = writer::apply(request, step).await?;
        if expired {
            writer::announce(request, None).await?;
        }
        Ok(expired)
    }
}
