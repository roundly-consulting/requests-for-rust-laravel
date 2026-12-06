//! The package's one error type, with the PHP twin's (translated) exception messages.

use approvals_for_rust_laravel::ApprovalsError;
use package_toolkit_for_rust_laravel::config::ConfigError;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use package_toolkit_for_rust_laravel::translation;

use crate::NAMESPACE;
use crate::enums::Status;

fn message(key: &str, replace: &[(&str, &str)]) -> String {
    translation::trans_with(&format!("{NAMESPACE}::messages.{key}"), replace)
}

/// Everything the requests API can fail with. Each variant is one of the PHP twin's exception
/// factories (named in its doc), with the same message, in the current locale.
#[derive(Debug, Clone, thiserror::Error, laravel::errors::Status)]
#[non_exhaustive]
pub enum RequestsError {
    /// `InvalidStatusTransition`: the enforced lifecycle graph doesn't allow the move.
    #[error("{}", message("invalid_status_transition", &[("from", from.as_str()), ("to", to.as_str())]))]
    #[status(409)]
    InvalidStatusTransition {
        /// The stored status.
        from: Status,
        /// The status asked for.
        to: Status,
    },

    /// `RequestAlreadyResolved`: the request is closed to the move (cancelled, expired, or its
    /// approval round is over).
    #[error("{}", message("request_already_resolved", &[("status", status.as_str())]))]
    #[status(409)]
    AlreadyResolved {
        /// The status it holds.
        status: Status,
    },

    /// `InvalidApprover::missing()`: a reopen replays an approval round whose named approver no
    /// longer exists.
    #[error("{}", message("approver_missing", &[("type", &approver.kind), ("id", &approver.id.to_string())]))]
    #[status(422)]
    ApproverMissing {
        /// The approver.
        approver: ModelRef,
    },

    /// The approvals builder's `mixedApprovers()`: flat approvers and stages together.
    #[error("An approval request takes either flat approvers (from()) or stages (stages()), not both.")]
    #[status(422)]
    MixedApprovers,

    /// A host model reference whose key the columns don't hold: an author key other than
    /// `REQUESTS_KEY_TYPE`'s, or an approver key other than approvals' (an integer by default, a
    /// UUID or a ULID with a key feature), or a non-canonical spelling (`"05"`).
    #[error("Only {} model keys are supported, [{}#{}] given.", crate::keys::accepted(), .0.kind, .0.id)]
    #[status(422)]
    UnsupportedKey(ModelRef),

    /// A request that isn't stored (it was deleted since it was read).
    #[error("Request [{0}] does not exist.")]
    #[status(404)]
    MissingRequest(crate::keys::RequestId),

    /// An approvals refusal: an outsider deciding (403), a finished round (409), an unknown
    /// workflow, a quorum the approvers can never meet (422). Responds with approvals' own status.
    #[error(transparent)]
    // The derive's status expression sees the error as `__laravel_error`; `tests/errors.rs` pins
    // that approvals' status comes through.
    #[status(approvals_status(__laravel_error))]
    Approvals(Box<ApprovalsError>),

    /// A setting the package can't run with (the PHP `InvalidConfigurationException`).
    #[error("{0}")]
    #[status(500)]
    InvalidConfiguration(ConfigError),

    /// A framework error: the database or the container failed.
    #[error("{0}")]
    #[status(500)]
    Framework(laravel::Error),
}

impl From<laravel::Error> for RequestsError {
    fn from(error: laravel::Error) -> Self {
        Self::lift(error)
    }
}

impl From<ApprovalsError> for RequestsError {
    fn from(error: ApprovalsError) -> Self {
        Self::Approvals(Box::new(error))
    }
}

impl RequestsError {
    /// The package error inside a framework error (one that crossed a transaction or a
    /// listener), else the framework error itself.
    #[must_use]
    pub fn lift(error: laravel::Error) -> Self {
        if let Some(requests) = error.downcast_ref::<Self>() {
            return requests.clone();
        }
        if let Some(approvals) = error.downcast_ref::<ApprovalsError>() {
            return Self::Approvals(Box::new(approvals.clone()));
        }
        Self::Framework(error)
    }

    /// Approvals' error, when it refused the call.
    #[must_use]
    pub fn approvals(&self) -> Option<&ApprovalsError> {
        match self {
            Self::Approvals(error) => Some(error),
            _ => None,
        }
    }
}

/// The status an approvals refusal responds with: approvals' own.
fn approvals_status(error: &RequestsError) -> laravel::http::StatusCode {
    match error {
        RequestsError::Approvals(approvals) => laravel::Error::from((**approvals).clone()).status(),
        _ => laravel::http::StatusCode::UNPROCESSABLE_ENTITY,
    }
}

/// The package error as a framework error, unwrapping a framework error it (or approvals inside
/// it) wrapped, so a deadlock stays recognisable to the transaction that retries it.
pub(crate) fn framework(error: RequestsError) -> laravel::Error {
    match error {
        RequestsError::Framework(inner) => inner,
        RequestsError::Approvals(approvals) => match *approvals {
            ApprovalsError::Framework(inner) => inner,
            other => laravel::Error::from(RequestsError::Approvals(Box::new(other))),
        },
        other => laravel::Error::from(other),
    }
}
