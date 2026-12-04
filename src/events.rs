//! The package's events, with the PHP twin's names and fields. Each runs its listeners where it
//! is dispatched, as PHP's synchronous events do: after the action's own transaction commits, or
//! inside approvals' transaction when the engine settles a round.

use laravel::event::Event;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::models::Request;

/// A request was created.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct RequestCreated {
    /// The request.
    pub request: Request,
}

/// A request moved to another status (the request carries the new one).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct RequestStatusChanged {
    /// The request, on its new status.
    pub request: Request,
}

/// A request was rejected; `actor` rejected it.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct RequestRejected {
    /// The request.
    pub request: Request,
    /// Who rejected it.
    pub actor: ModelRef,
}

/// A request was cancelled.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct RequestCancelled {
    /// The request.
    pub request: Request,
}

/// A request expired.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct RequestExpired {
    /// The request.
    pub request: Request,
}

/// `actor` approved a request (it may still wait for other approvers).
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct ApprovalRecorded {
    /// The request.
    pub request: Request,
    /// Who approved it.
    pub actor: ModelRef,
}

/// `actor` reopened a request: its decision was withdrawn, or the request moved back to `New`.
#[derive(Debug, Clone, Event)]
#[event(at_dispatch)]
pub struct ApprovalRevoked {
    /// The request.
    pub request: Request,
    /// Who reopened it.
    pub actor: ModelRef,
}
