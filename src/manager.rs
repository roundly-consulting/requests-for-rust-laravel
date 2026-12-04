//! The contract's implementation: thin methods that run an action each.

use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::actions::{CancelRequest, CreateRequest, ExpireDueRequests, ExpireRequest, ResolveRequest};
use crate::contract::RequestsApi;
use crate::data::NewRequest;
use crate::enums::Status;
use crate::error::RequestsError;
use crate::models::Request;
use crate::support::guard;

/// The package's API (the PHP `RequestManager`).
#[derive(Debug, Clone, Copy, Default)]
pub struct RequestsManager;

#[async_trait]
impl RequestsApi for RequestsManager {
    async fn create(&self, input: NewRequest) -> Result<Request, RequestsError> {
        CreateRequest::new().execute(input).await
    }

    async fn approve(
        &self,
        request: &Request,
        actor: &ModelRef,
        reason: Option<String>,
    ) -> Result<Request, RequestsError> {
        ResolveRequest::new()
            .execute(request, actor, Status::Approved, reason)
            .await
    }

    async fn reject(
        &self,
        request: &Request,
        actor: &ModelRef,
        reason: Option<String>,
    ) -> Result<Request, RequestsError> {
        ResolveRequest::new()
            .execute(request, actor, Status::Rejected, reason)
            .await
    }

    async fn reopen(
        &self,
        request: &Request,
        actor: &ModelRef,
        reason: Option<String>,
    ) -> Result<Request, RequestsError> {
        ResolveRequest::new().execute(request, actor, Status::New, reason).await
    }

    async fn cancel(&self, request: &Request) -> Result<Request, RequestsError> {
        CancelRequest::new().execute(request).await
    }

    async fn expire(&self, request: &Request) -> Result<Request, RequestsError> {
        ExpireRequest::new().execute(request).await
    }

    async fn expire_due(&self, dry_run: bool, chunk: u64) -> Result<u64, RequestsError> {
        ExpireDueRequests::new().execute(dry_run, chunk).await
    }

    fn can_transition(&self, request: &Request, to: Status) -> bool {
        guard::allows(request.status, to)
    }

    async fn authored_by(&self, author: &ModelRef, status: Option<Status>) -> Result<Vec<Request>, RequestsError> {
        let query = Request::query()
            .filter(Request::authored_by(author))
            .filter(Request::kept());
        let query = match status {
            Some(status) => query.filter(Request::with_status(status)),
            None => query,
        };
        Ok(query.order_by(Request::id.asc()).get().await?)
    }
}
