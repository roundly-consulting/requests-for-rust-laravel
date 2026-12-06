//! The status each error responds with: approvals' refusals keep approvals' own.

// Integer keys; `tests/string_keys.rs` covers the `uuid-*` / `ulid-*` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

use approvals_for_rust_laravel::{ApprovalStatus, ApprovalsError};
use package_toolkit_for_rust_laravel::reference::ModelRef;
use requests_for_rust_laravel::RequestsError;

fn status(error: RequestsError) -> u16 {
    laravel::Error::from(error).status().as_u16()
}

#[test]
fn an_approvals_refusal_responds_with_approvals_own_status() {
    let outsider = ModelRef::new("user", 7_i64);
    assert_eq!(status(ApprovalsError::NotAuthorized(outsider).into()), 403);
    let closed = ApprovalsError::ClosedRequest {
        request: 1,
        status: ApprovalStatus::Approved,
    };
    assert_eq!(status(closed.into()), 409);
    assert_eq!(status(ApprovalsError::InvalidConfirmationPayload.into()), 422);
    assert_eq!(status(RequestsError::MissingRequest(1)), 404);
}
