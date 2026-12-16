use approvals_for_rust_laravel::{HasApprovals, RequiresApproval};
use laravel::db::{Condition, col};
use laravel::model::{Faker, IntoCreate, create, factory, model, update};
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::enums::Status;
use crate::error::RequestsError;
use crate::keys::{self, ApproverKey, HostKey, RequestId};
use crate::support::time;

/// One request (`requests`): its status, who authored it, what it is about, the keys of the
/// approvers it declared, and its deadline. Soft-deleted like the PHP twin's: `Request::query()`
/// sees every row, [`Request::kept`] is the live-rows filter.
///
/// Stored in approvals under the morph name `request`: a request's approval rounds name it as
/// their subject.
#[model(morph = "request")]
pub struct Request {
    /// The key: an integer, or a UUID / ULID with the `uuid-ids` / `ulid-ids` feature.
    pub id: RequestId,
    /// Where it is in its lifecycle.
    #[default]
    pub status: Status,
    /// The author's morph name; `None` without an author.
    pub author_type: Option<String>,
    /// The author's key: an integer, or a UUID / ULID with the `uuid-keys` / `ulid-keys` feature.
    pub author_id: Option<HostKey>,
    /// What kind of request it is (the host's own vocabulary).
    pub r#type: Option<String>,
    /// Its title.
    pub title: Option<String>,
    /// Its description.
    pub description: Option<String>,
    /// The host's own data (a JSON value).
    pub meta: Option<Value>,
    /// The declared approvers' keys, each approver once (a JSON array).
    pub require_approvals_from: Option<Value>,
    /// When it expires while open; `None` never.
    pub expires_at: Option<Timestamp>,
    /// When it was created.
    pub created_at: Option<Timestamp>,
    /// When it last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was trashed (soft-deleted).
    pub deleted_at: Option<Timestamp>,
}

impl Default for Request {
    /// An unsaved request: a key that matches no row (`0`, the nil UUID or the zero ULID), every
    /// other field empty.
    fn default() -> Self {
        Self {
            id: <RequestId as keys::Unmatched>::unmatched(),
            status: Status::default(),
            author_type: None,
            author_id: None,
            r#type: None,
            title: None,
            description: None,
            meta: None,
            require_approvals_from: None,
            expires_at: None,
            created_at: None,
            updated_at: None,
            deleted_at: None,
            __connection: laravel::model::__Connection::default(),
        }
    }
}

impl HasApprovals for Request {}

impl RequiresApproval for Request {}

impl Request {
    /// Rows not trashed: `deleted_at IS NULL` (the PHP `SoftDeletes` scope).
    #[must_use]
    pub fn kept() -> Condition {
        col("requests.deleted_at").is_null()
    }

    /// The trashed rows only (the PHP `onlyTrashed()`).
    #[must_use]
    pub fn only_trashed() -> Condition {
        col("requests.deleted_at").is_not_null()
    }

    /// Requests on `status` (the PHP `withStatus` scope).
    #[must_use]
    pub fn with_status(status: Status) -> Condition {
        Self::status.eq(status)
    }

    /// Open requests (`New`).
    #[must_use]
    pub fn pending() -> Condition {
        Self::with_status(Status::New)
    }

    /// Approved requests.
    #[must_use]
    pub fn approved() -> Condition {
        Self::with_status(Status::Approved)
    }

    /// Rejected requests.
    #[must_use]
    pub fn rejected() -> Condition {
        Self::with_status(Status::Rejected)
    }

    /// Cancelled requests.
    #[must_use]
    pub fn cancelled() -> Condition {
        Self::with_status(Status::Cancelled)
    }

    /// Open requests past their deadline: what the sweep expires (the PHP `expired` scope).
    #[must_use]
    pub fn expired() -> Condition {
        Self::expiring_before(time::now())
    }

    /// Open requests whose deadline is before `moment`.
    #[must_use]
    pub fn expiring_before(moment: Timestamp) -> Condition {
        Self::status.eq(Status::New) & Self::expires_at.is_not_null() & Self::expires_at.lt(Some(moment))
    }

    /// Requests authored by `author`. A key the author columns don't hold, or a non-canonical
    /// spelling of one (`"05"`), matches nothing.
    #[must_use]
    pub fn authored_by(author: &ModelRef) -> Condition {
        match keys::parse(&author.id) {
            Some(id) => Self::author_type.eq(Some(author.kind.clone())) & Self::author_id.eq(Some(id)),
            None => laravel::db::any(Vec::<Condition>::new()),
        }
    }

    /// Who authored it; `None` without an author.
    #[must_use]
    pub fn author(&self) -> Option<ModelRef> {
        match (&self.author_type, self.author_id) {
            (Some(kind), Some(id)) => Some(ModelRef::new(kind.clone(), id)),
            _ => None,
        }
    }

    /// This request as a host-model reference (`request`, its key): what approvals stores.
    #[must_use]
    pub fn model_ref(&self) -> ModelRef {
        ModelRef::new(<Self as laravel::model::Model>::META.morph, self.id)
    }

    /// The declared approvers' keys, in order.
    #[must_use]
    pub fn required_approver_ids(&self) -> Vec<ApproverKey> {
        self.require_approvals_from
            .as_ref()
            .and_then(Value::as_array)
            .map_or_default(|ids| ids.iter().filter_map(keys::approver_from_json).collect())
    }

    /// Whether it is open and past its deadline.
    #[must_use]
    pub fn is_expired(&self) -> bool {
        self.is_expired_at(laravel::now().timestamp())
    }

    /// Whether it is open and its deadline is before `at`.
    #[must_use]
    pub fn is_expired_at(&self, at: Timestamp) -> bool {
        self.status.is_open() && self.expires_at.is_some_and(|expires_at| expires_at < at)
    }

    /// Whether it was trashed.
    #[must_use]
    pub fn trashed(&self) -> bool {
        self.deleted_at.is_some()
    }

    /// Soft-deletes it.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn trash(&mut self) -> Result<(), RequestsError> {
        update!(self {
            deleted_at: Some(time::now())
        })
        .await?;
        Ok(())
    }

    /// Restores a soft-deleted request.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn restore(&mut self) -> Result<(), RequestsError> {
        update!(self { deleted_at: None }).await?;
        Ok(())
    }

    /// Deletes it permanently.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn force_delete(self) -> Result<(), RequestsError> {
        self.delete().await?;
        Ok(())
    }
}

/// Builds requests with a type, title and description, on a random status (the PHP
/// `RequestFactory`).
#[factory(Request)]
pub struct RequestFactory;

impl RequestFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Request> {
        create!(Request {
            status: *fake.pick(&Status::ALL),
            r#type: Some(fake.word()),
            title: Some(fake.words(3)),
            description: Some(fake.sentence()),
        })
    }

    /// On `status`.
    #[must_use]
    pub fn status(self, status: Status) -> Self {
        self.state(move |request, _| request.status(status))
    }

    /// Open (`New`).
    #[must_use]
    pub fn pending(self) -> Self {
        self.status(Status::New)
    }

    /// Approved.
    #[must_use]
    pub fn approved(self) -> Self {
        self.status(Status::Approved)
    }

    /// Rejected.
    #[must_use]
    pub fn rejected(self) -> Self {
        self.status(Status::Rejected)
    }

    /// Cancelled.
    #[must_use]
    pub fn cancelled(self) -> Self {
        self.status(Status::Cancelled)
    }

    /// Open and a day past its deadline: ready for the sweep.
    #[must_use]
    pub fn expired(self) -> Self {
        self.state(|request, _| {
            request
                .status(Status::New)
                .expires_at(Some(time::plus_minutes(time::now(), -24 * 60)))
        })
    }

    /// Declaring the approvers keyed `ids`.
    #[must_use]
    pub fn requiring(self, ids: impl IntoIterator<Item = ApproverKey>) -> Self {
        let ids = Value::Array(ids.into_iter().map(keys::approver_json).collect());
        self.state(move |request, _| request.require_approvals_from(Some(ids.clone())))
    }

    /// Authored by `author`.
    ///
    /// # Panics
    ///
    /// When the reference's key isn't one the author columns hold ([`HostKey`]).
    #[must_use]
    pub fn authored_by(self, author: &ModelRef) -> Self {
        let (kind, id) = parts(author);
        self.state(move |request, _| request.author_type(Some(kind.clone())).author_id(Some(id)))
    }
}

// A factory is test tooling: a string key here is a mistake in the test, not host input.
#[allow(clippy::panic)]
fn parts(reference: &ModelRef) -> (String, HostKey) {
    match keys::parse(&reference.id) {
        Some(id) => (reference.kind.clone(), id),
        None => panic!(
            "the author columns hold {} keys; [{}] has the key [{}]",
            keys::described(keys::host_key_type()),
            reference.kind,
            reference.id
        ),
    }
}
