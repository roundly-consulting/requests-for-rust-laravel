//! The trait host models implement to author requests. Every method goes through
//! [`requests()`](crate::requests), so a fake sees each call.

use laravel::model::Model;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::Status;
use crate::error::RequestsError;
use crate::helper::{PendingRequest, api, make};
use crate::keys::HostKey;
use crate::models::Request;

fn reference<M: Model<Key = HostKey>>(model: &M) -> ModelRef {
    ModelRef::new(M::META.morph, *M::META.key.get(model))
}

/// A host model that authors requests (a user, a team). The PHP `HasRequests` concern.
pub trait HasRequests: Model<Key = HostKey> + Send + Sync + 'static {
    /// The requests it authored, oldest first.
    fn authored_requests(&self) -> impl Future<Output = Result<Vec<Request>, RequestsError>> + Send {
        let me = reference(self);
        async move { api().await?.authored_by(&me, None).await }
    }

    /// Its open requests (`New`).
    fn open_requests(&self) -> impl Future<Output = Result<Vec<Request>, RequestsError>> + Send {
        let me = reference(self);
        async move { api().await?.authored_by(&me, Some(Status::New)).await }
    }

    /// Its approved requests.
    fn approved_requests(&self) -> impl Future<Output = Result<Vec<Request>, RequestsError>> + Send {
        let me = reference(self);
        async move { api().await?.authored_by(&me, Some(Status::Approved)).await }
    }

    /// Its rejected requests.
    fn rejected_requests(&self) -> impl Future<Output = Result<Vec<Request>, RequestsError>> + Send {
        let me = reference(self);
        async move { api().await?.authored_by(&me, Some(Status::Rejected)).await }
    }

    /// Starts a request authored by this model.
    fn make_request(&self) -> PendingRequest {
        make().author(reference(self))
    }
}
