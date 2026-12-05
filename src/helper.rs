//! The facade stand-ins: the API as registered in the container, and the fluent builder over it
//! (the PHP `Requests::make()`).

use approvals_for_rust_laravel::{ApprovalRule, StageDefinition};
use laravel::container::Inject;
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::contract::RequestsApi;
use crate::data::NewRequest;
use crate::enums::Status;
use crate::error::RequestsError;
use crate::models::Request;

/// The package's API, as registered in the container: the manager, or a fake in tests.
///
/// # Errors
///
/// [`NoApplication`](package_toolkit_for_rust_laravel::app::NoApplication) outside a running
/// application, or the container's error when the provider isn't registered.
pub async fn requests() -> laravel::Result<Inject<dyn RequestsApi>> {
    package_toolkit_for_rust_laravel::app::resolve::<dyn RequestsApi>().await
}

/// [`requests()`], with the package's error.
pub(crate) async fn api() -> Result<Inject<dyn RequestsApi>, RequestsError> {
    Ok(requests().await?)
}

/// Starts a request: set it up and finish with [`PendingRequest::create`].
pub fn make() -> PendingRequest {
    PendingRequest {
        input: NewRequest::new(),
    }
}

/// A request being built (the PHP `RequestBuilder`). [`create`](Self::create) goes through
/// [`requests()`], so a fake sees it.
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub struct PendingRequest {
    input: NewRequest,
}

impl PendingRequest {
    /// Starts on `status`.
    pub fn status(mut self, status: Status) -> Self {
        self.input = self.input.status(status);
        self
    }

    /// Authored by `author`.
    pub fn author(mut self, author: ModelRef) -> Self {
        self.input = self.input.author(author);
        self
    }

    /// Of the kind `kind` (the `type` column).
    pub fn kind(mut self, kind: impl Into<String>) -> Self {
        self.input = self.input.kind(kind);
        self
    }

    /// Titled `title`.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.input = self.input.title(title);
        self
    }

    /// Described as `description`.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.input = self.input.description(description);
        self
    }

    /// Carrying `meta`, stored as JSON.
    pub fn meta(mut self, meta: impl Into<Value>) -> Self {
        self.input = self.input.meta(meta);
        self
    }

    /// The declared approvers: only they (or their delegates) may decide it.
    pub fn require_approvals_from(mut self, approvers: impl IntoIterator<Item = ModelRef>) -> Self {
        self.input = self.input.require_approvals_from(approvers);
        self
    }

    /// The rule that resolves the round.
    pub fn rule(mut self, rule: ApprovalRule) -> Self {
        self.input = self.input.rule(rule);
        self
    }

    /// The quorum or weight threshold.
    pub fn quorum(mut self, quorum: i64) -> Self {
        self.input = self.input.quorum(quorum);
        self
    }

    /// An ad-hoc, sequential approval pipeline.
    pub fn stages(mut self, stages: impl IntoIterator<Item = StageDefinition>) -> Self {
        self.input = self.input.stages(stages);
        self
    }

    /// Whether a rejected stage rejects the whole request.
    pub fn reject_on_stage_rejection(mut self, reject: bool) -> Self {
        self.input = self.input.reject_on_stage_rejection(reject);
        self
    }

    /// Opens the round from the named workflow preset.
    pub fn workflow(mut self, name: impl Into<String>) -> Self {
        self.input = self.input.workflow(name);
        self
    }

    /// Approver groups, one per stage, for a staged workflow preset.
    pub fn stage_approvers(mut self, groups: impl IntoIterator<Item = Vec<ModelRef>>) -> Self {
        self.input = self.input.stage_approvers(groups);
        self
    }

    /// Expires at `at`.
    pub fn expires_at(mut self, at: Timestamp) -> Self {
        self.input = self.input.expires_at(at);
        self
    }

    /// The input it creates.
    #[must_use]
    pub fn input(&self) -> &NewRequest {
        &self.input
    }

    /// The input it creates, by value (the PHP `toDto()`).
    #[must_use]
    pub fn into_input(self) -> NewRequest {
        self.input
    }

    /// Creates it.
    ///
    /// # Errors
    ///
    /// As [`RequestsApi::create`].
    pub async fn create(self) -> Result<Request, RequestsError> {
        api().await?.create(self.input).await
    }
}
