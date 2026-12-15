//! A recording test double for the API (the PHP `Requests::fake()`).

use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};

use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::contract::RequestsApi;
use crate::data::NewRequest;
use crate::enums::Status;
use crate::error::RequestsError;
use crate::manager::RequestsManager;
use crate::models::Request;
use crate::support::draft;

/// One approve, reject or reopen call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedDecision {
    /// The request's key.
    pub request: crate::keys::RequestId,
    /// Who decided.
    pub actor: ModelRef,
    /// Why.
    pub reason: Option<String>,
}

impl RecordedDecision {
    /// Whether it is about `request` (by `actor`, with `reason`, when given). The actor's key
    /// matches in any spelling approvals reads as the same approver (`5` and `"5"`, a ULID in
    /// either case).
    #[must_use]
    pub fn matches(&self, request: &Request, actor: Option<&ModelRef>, reason: Option<&str>) -> bool {
        self.request == request.id
            && actor.is_none_or(|actor| {
                self.actor.kind == actor.kind
                    && approvals_for_rust_laravel::support::keys::same(&self.actor.id, &actor.id)
            })
            && reason.is_none_or(|reason| self.reason.as_deref() == Some(reason))
    }
}

#[derive(Debug, Default)]
struct Records {
    created: Vec<NewRequest>,
    approved: Vec<RecordedDecision>,
    rejected: Vec<RecordedDecision>,
    reopened: Vec<RecordedDecision>,
    cancelled: Vec<crate::keys::RequestId>,
    expired: Vec<crate::keys::RequestId>,
    expired_due: Vec<bool>,
}

/// The package's API for host tests (the PHP `Requests::fake()`). Nothing is written: `create`
/// records the input and returns the unsaved request it would store, under a key of its own below
/// zero (`-1`, `-2`, …), so the assertions tell two created requests apart as the PHP fake's
/// instance match does (a refused input is still recorded, then fails as the manager refuses it); decisions, reopens, cancels and expiries
/// are recorded and the request comes back as given; `expire_due` is recorded and only counts the
/// due requests. `can_transition` and `authored_by` answer for real.
///
/// ```ignore
/// let fake = Arc::new(RequestsFake::new());
/// app.swap_as(fake.clone() as Arc<dyn RequestsApi>);
/// // … run the code under test …
/// fake.assert_approved(&request, Some(&ModelRef::of(&ada)), None);
/// ```
#[derive(Debug, Default)]
pub struct RequestsFake {
    manager: RequestsManager,
    records: Mutex<Records>,
    keys: AtomicI64,
}

impl RequestsFake {
    /// An empty fake.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn record(&self, change: impl FnOnce(&mut Records)) {
        if let Ok(mut records) = self.records.lock() {
            change(&mut records);
        }
    }

    fn read<T: Default>(&self, read: impl FnOnce(&Records) -> T) -> T {
        self.records.lock().map_or_default(|records| read(&records))
    }

    /// Every created input, in order.
    pub fn created(&self) -> Vec<NewRequest> {
        self.read(|records| records.created.clone())
    }

    /// Every approve call, in order.
    pub fn approved(&self) -> Vec<RecordedDecision> {
        self.read(|records| records.approved.clone())
    }

    /// Every reject call, in order.
    pub fn rejected(&self) -> Vec<RecordedDecision> {
        self.read(|records| records.rejected.clone())
    }

    /// Every reopen call, in order.
    pub fn reopened(&self) -> Vec<RecordedDecision> {
        self.read(|records| records.reopened.clone())
    }

    /// Asserts a request was created (exactly `times` when given).
    ///
    /// # Panics
    ///
    /// When it wasn't.
    #[track_caller]
    pub fn assert_created(&self, times: Option<usize>) {
        let count = self.read(|records| records.created.len());
        match times {
            None => assert!(count > 0, "Expected a request to be created, but none were."),
            Some(times) => assert!(count == times, "Expected {times} created request(s)."),
        }
    }

    /// Asserts no request was created.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_created(&self) {
        let none = self.read(|records| records.created.is_empty());
        assert!(none, "Expected no requests to be created.");
    }

    /// Asserts `request` was approved (by `actor`, with `reason`, when given).
    ///
    /// # Panics
    ///
    /// When it wasn't.
    #[track_caller]
    pub fn assert_approved(&self, request: &Request, actor: Option<&ModelRef>, reason: Option<&str>) {
        let found = self
            .approved()
            .iter()
            .any(|record| record.matches(request, actor, reason));
        assert!(found, "Expected the request to be approved{}.", describe(actor, reason));
    }

    /// Asserts no request was approved.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_approved(&self) {
        assert!(self.approved().is_empty(), "Expected no request to be approved.");
    }

    /// Asserts `request` was rejected (by `actor`, with `reason`, when given).
    ///
    /// # Panics
    ///
    /// When it wasn't.
    #[track_caller]
    pub fn assert_rejected(&self, request: &Request, actor: Option<&ModelRef>, reason: Option<&str>) {
        let found = self
            .rejected()
            .iter()
            .any(|record| record.matches(request, actor, reason));
        assert!(found, "Expected the request to be rejected{}.", describe(actor, reason));
    }

    /// Asserts no request was rejected.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_rejected(&self) {
        assert!(self.rejected().is_empty(), "Expected no request to be rejected.");
    }

    /// Asserts `request` was reopened (by `actor`, with `reason`, when given).
    ///
    /// # Panics
    ///
    /// When it wasn't.
    #[track_caller]
    pub fn assert_reopened(&self, request: &Request, actor: Option<&ModelRef>, reason: Option<&str>) {
        let found = self
            .reopened()
            .iter()
            .any(|record| record.matches(request, actor, reason));
        assert!(found, "Expected the request to be reopened{}.", describe(actor, reason));
    }

    /// Asserts no request was reopened.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_reopened(&self) {
        assert!(self.reopened().is_empty(), "Expected no request to be reopened.");
    }

    /// Asserts `request` was cancelled.
    ///
    /// # Panics
    ///
    /// When it wasn't.
    #[track_caller]
    pub fn assert_cancelled(&self, request: &Request) {
        let found = self.read(|records| records.cancelled.contains(&request.id));
        assert!(found, "Expected the request to be cancelled.");
    }

    /// Asserts no request was cancelled.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_cancelled(&self) {
        let none = self.read(|records| records.cancelled.is_empty());
        assert!(none, "Expected no request to be cancelled.");
    }

    /// Asserts `request` was expired.
    ///
    /// # Panics
    ///
    /// When it wasn't.
    #[track_caller]
    pub fn assert_expired(&self, request: &Request) {
        let found = self.read(|records| records.expired.contains(&request.id));
        assert!(found, "Expected the request to be expired.");
    }

    /// Asserts no request was expired.
    ///
    /// # Panics
    ///
    /// When one was.
    #[track_caller]
    pub fn assert_nothing_expired(&self) {
        let none = self.read(|records| records.expired.is_empty());
        assert!(none, "Expected no request to be expired.");
    }

    /// Asserts the sweep ran (with that dry-run flag, when given).
    ///
    /// # Panics
    ///
    /// When it didn't.
    #[track_caller]
    pub fn assert_expired_due(&self, dry_run: Option<bool>) {
        let found = self.read(|records| {
            records
                .expired_due
                .iter()
                .any(|recorded| dry_run.is_none_or(|dry_run| *recorded == dry_run))
        });
        assert!(
            found,
            "{}",
            match dry_run {
                None => "Expected due requests to be expired, but expire_due() was not called.",
                Some(true) => "Expected a dry-run expire_due() call, but none was made.",
                Some(false) => "Expected a live expire_due() call, but none was made.",
            }
        );
    }

    /// Asserts the sweep never ran.
    ///
    /// # Panics
    ///
    /// When it did.
    #[track_caller]
    pub fn assert_nothing_expired_due(&self) {
        let none = self.read(|records| records.expired_due.is_empty());
        assert!(none, "Expected expire_due() not to be called.");
    }
}

fn describe(actor: Option<&ModelRef>, reason: Option<&str>) -> String {
    format!(
        "{}{}",
        if actor.is_some() { " by the given actor" } else { "" },
        reason.map_or_default(|reason| format!(" with reason [{reason}]"))
    )
}

fn decision(request: &Request, actor: &ModelRef, reason: Option<String>) -> RecordedDecision {
    RecordedDecision {
        request: request.id,
        actor: actor.clone(),
        reason,
    }
}

#[async_trait]
impl RequestsApi for RequestsFake {
    async fn create(&self, input: NewRequest) -> Result<Request, RequestsError> {
        // The default TTL comes from the config, which only a running application has.
        package_toolkit_for_rust_laravel::app::ensure_running("RequestsFake")?;
        self.record(|records| records.created.push(input.clone()));
        let mut request = draft::from(&input)?.unsaved(input);
        request.id = crate::keys::unsaved_id(self.keys.fetch_add(1, Ordering::Relaxed));
        Ok(request)
    }

    async fn approve(
        &self,
        request: &Request,
        actor: &ModelRef,
        reason: Option<String>,
    ) -> Result<Request, RequestsError> {
        self.record(|records| records.approved.push(decision(request, actor, reason)));
        Ok(request.clone())
    }

    async fn reject(
        &self,
        request: &Request,
        actor: &ModelRef,
        reason: Option<String>,
    ) -> Result<Request, RequestsError> {
        self.record(|records| records.rejected.push(decision(request, actor, reason)));
        Ok(request.clone())
    }

    async fn reopen(
        &self,
        request: &Request,
        actor: &ModelRef,
        reason: Option<String>,
    ) -> Result<Request, RequestsError> {
        self.record(|records| records.reopened.push(decision(request, actor, reason)));
        Ok(request.clone())
    }

    async fn cancel(&self, request: &Request) -> Result<Request, RequestsError> {
        self.record(|records| records.cancelled.push(request.id));
        Ok(request.clone())
    }

    async fn expire(&self, request: &Request) -> Result<Request, RequestsError> {
        self.record(|records| records.expired.push(request.id));
        Ok(request.clone())
    }

    async fn expire_due(&self, dry_run: bool, chunk: u64) -> Result<u64, RequestsError> {
        self.record(|records| records.expired_due.push(dry_run));
        self.manager.expire_due(true, chunk).await
    }

    fn can_transition(&self, request: &Request, to: Status) -> bool {
        self.manager.can_transition(request, to)
    }

    async fn authored_by(&self, author: &ModelRef, status: Option<Status>) -> Result<Vec<Request>, RequestsError> {
        self.manager.authored_by(author, status).await
    }
}
