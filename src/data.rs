//! The inputs of the API (the PHP twin's `CreateRequestDto` and `RequestBuilder` state).

use approvals_for_rust_laravel::{ApprovalRule, StageDefinition};
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::enums::Status;

/// A request to create (the PHP `CreateRequestDto`). Build it with [`NewRequest::new`] and the
/// setters, or through [`make()`](crate::make).
///
/// Its approval round, when it calls for one, comes from (in this order): a named workflow
/// preset, an ad-hoc staged pipeline, or the flat declared approvers under a rule. A request
/// without approvers opens no round and is resolved by the first decision.
#[derive(Debug, Clone, PartialEq)]
pub struct NewRequest {
    /// The status it starts on (`New` by default).
    pub status: Status,
    /// Who authored it.
    pub author: Option<ModelRef>,
    /// What kind of request it is.
    pub kind: Option<String>,
    /// Its title.
    pub title: Option<String>,
    /// Its description.
    pub description: Option<String>,
    /// The host's own data, stored as JSON.
    pub meta: Option<Value>,
    /// The declared approvers of a flat request (or flat workflow preset): only they, or their
    /// delegates, may decide it. Their keys are stored on the request.
    pub approvers: Vec<ModelRef>,
    /// Its deadline; `REQUESTS_DEFAULT_TTL` from now when `None` (no deadline without one).
    pub expires_at: Option<Timestamp>,
    /// The rule of a flat round.
    pub rule: ApprovalRule,
    /// The quorum or weight threshold of the quorum and weighted rules.
    pub quorum: Option<i64>,
    /// An ad-hoc, sequential approval pipeline.
    pub stages: Vec<StageDefinition>,
    /// A named workflow preset (`APPROVALS_WORKFLOWS`).
    pub workflow: Option<String>,
    /// Approver groups, one per stage, for a staged workflow preset.
    pub stage_approvers: Vec<Vec<ModelRef>>,
    /// Whether a rejection in any stage rejects the whole staged request.
    pub reject_on_stage_rejection: bool,
}

impl Default for NewRequest {
    fn default() -> Self {
        Self {
            status: Status::New,
            author: None,
            kind: None,
            title: None,
            description: None,
            meta: None,
            approvers: Vec::new(),
            expires_at: None,
            rule: ApprovalRule::Unanimous,
            quorum: None,
            stages: Vec::new(),
            workflow: None,
            stage_approvers: Vec::new(),
            reject_on_stage_rejection: true,
        }
    }
}

impl NewRequest {
    /// A new request without an author, details or approvers.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts on `status`.
    #[must_use]
    pub fn status(mut self, status: Status) -> Self {
        self.status = status;
        self
    }

    /// Authored by `author`.
    #[must_use]
    pub fn author(mut self, author: ModelRef) -> Self {
        self.author = Some(author);
        self
    }

    /// Of the kind `kind` (the `type` column).
    #[must_use]
    pub fn kind(mut self, kind: impl Into<String>) -> Self {
        self.kind = Some(kind.into());
        self
    }

    /// Titled `title`.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Described as `description`.
    #[must_use]
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Carrying `meta` (any serializable value, stored as JSON).
    #[must_use]
    pub fn meta(mut self, meta: impl Into<Value>) -> Self {
        self.meta = Some(meta.into());
        self
    }

    /// The declared approvers: only they (or their delegates) may decide the request.
    #[must_use]
    pub fn require_approvals_from(mut self, approvers: impl IntoIterator<Item = ModelRef>) -> Self {
        self.approvers = approvers.into_iter().collect();
        self
    }

    /// The rule that resolves the round (unanimous, quorum, any or weighted).
    #[must_use]
    pub fn rule(mut self, rule: ApprovalRule) -> Self {
        self.rule = rule;
        self
    }

    /// The quorum or weight threshold for the quorum and weighted rules.
    #[must_use]
    pub fn quorum(mut self, quorum: i64) -> Self {
        self.quorum = Some(quorum);
        self
    }

    /// An ad-hoc, sequential approval pipeline: each stage opens once the previous one clears.
    #[must_use]
    pub fn stages(mut self, stages: impl IntoIterator<Item = StageDefinition>) -> Self {
        self.stages = stages.into_iter().collect();
        self
    }

    /// Whether a rejection in any stage rejects the whole staged request (the default).
    #[must_use]
    pub fn reject_on_stage_rejection(mut self, reject: bool) -> Self {
        self.reject_on_stage_rejection = reject;
        self
    }

    /// Opens the round from the named workflow preset. Give flat approvers with
    /// [`require_approvals_from`](Self::require_approvals_from), or one group per stage with
    /// [`stage_approvers`](Self::stage_approvers) for a staged preset. The round expires with the
    /// request; without a deadline it keeps the preset's own expiry.
    #[must_use]
    pub fn workflow(mut self, name: impl Into<String>) -> Self {
        self.workflow = Some(name.into());
        self
    }

    /// Approver groups, one per stage, for a staged workflow preset.
    #[must_use]
    pub fn stage_approvers(mut self, groups: impl IntoIterator<Item = Vec<ModelRef>>) -> Self {
        self.stage_approvers = groups.into_iter().collect();
        self
    }

    /// Expires at `at`.
    #[must_use]
    pub fn expires_at(mut self, at: Timestamp) -> Self {
        self.expires_at = Some(at);
        self
    }
}
