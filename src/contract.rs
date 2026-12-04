//! The package's API: what the [`requests()`](crate::requests) helper resolves.

use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::data::NewRequest;
use crate::enums::Status;
use crate::error::RequestsError;
use crate::models::Request;

/// Everything the package offers an application: creating requests, deciding, reopening,
/// cancelling and expiring them, and the sweep. Host models come in as `{type, id}` references
/// ([`ModelRef`]).
#[async_trait]
pub trait RequestsApi: Send + Sync {
    /// Creates a request and opens its approval round.
    async fn create(&self, input: NewRequest) -> Result<Request, RequestsError>;

    /// Records `actor`'s approval (with `reason`); the request as stored now.
    async fn approve(
        &self,
        request: &Request,
        actor: &ModelRef,
        reason: Option<String>,
    ) -> Result<Request, RequestsError>;

    /// Records `actor`'s rejection (with `reason`); the request as stored now.
    async fn reject(
        &self,
        request: &Request,
        actor: &ModelRef,
        reason: Option<String>,
    ) -> Result<Request, RequestsError>;

    /// Moves a decided (or expired) request back to `New` so it can be decided again; a finished
    /// approval round is replaced by a fresh one with the same approvers. Authorize who may
    /// reopen in your app: approvals' decision gate is asked when it is on.
    async fn reopen(
        &self,
        request: &Request,
        actor: &ModelRef,
        reason: Option<String>,
    ) -> Result<Request, RequestsError>;

    /// Cancels a request and closes its approval round.
    async fn cancel(&self, request: &Request) -> Result<Request, RequestsError>;

    /// Expires a request and closes its approval round.
    async fn expire(&self, request: &Request) -> Result<Request, RequestsError>;

    /// Expires every open request whose deadline has passed, `chunk` rows at a time; how many (on
    /// a dry run, how many are due). Pending approval decisions lapse separately, through
    /// approvals' `expire`.
    async fn expire_due(&self, dry_run: bool, chunk: u64) -> Result<u64, RequestsError>;

    /// Whether the lifecycle graph lets `request` move to `to` (the rule
    /// `REQUESTS_ENFORCE_TRANSITIONS` enforces). Staying on the same status is allowed.
    fn can_transition(&self, request: &Request, to: Status) -> bool;

    /// The requests `author` authored (on `status` when given), oldest first.
    async fn authored_by(&self, author: &ModelRef, status: Option<Status>) -> Result<Vec<Request>, RequestsError>;
}
