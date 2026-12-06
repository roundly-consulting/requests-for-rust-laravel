//! # Requests for Laravel Rust
//!
//! Requests from your models (a leave request, a purchase order, an access request) decided
//! through the approvals engine: declared approvers under a unanimous, quorum, any or weighted
//! rule, a staged pipeline, or a named workflow preset. A guarded status lifecycle keeps a
//! cancelled request cancelled and an expired one closed until it is reopened; reopening replays
//! the finished round; deadlines expire requests one by one or through the `requests:expire`
//! sweep. The Rust twin of `requests-for-laravel`: same table, same rules, same messages.
//!
//! The public API comes in three layers that run the same code:
//!
//! - [`requests()`] and [`make()`]: the facade stand-ins, resolving the [`RequestsApi`] contract
//!   from the container (a test can swap in [`RequestsFake`]);
//! - [`RequestsManager`]: the contract's implementation, for dependency injection;
//! - [`actions`]: the use cases themselves.
//!
//! Authors opt in with one line, [`HasRequests`].
//!
//! ```ignore
//! providers.add(ApprovalsServiceProvider::new().approver::<User>());
//! providers.add(RequestsServiceProvider::new().approver::<User>());
//!
//! let request = make().author(ModelRef::of(&ada)).require_approvals_from([ModelRef::of(&bob)]).create().await?;
//! let request = requests().await?.approve(&request, &ModelRef::of(&bob), None).await?;
//! ```

pub mod actions;
/// The `requests:expire` console command.
pub mod commands;
mod config;
mod contract;
pub mod data;
mod enums;
mod error;
pub mod events;
mod fake;
mod helper;
mod keys;
/// The listener that mirrors approval rounds onto requests.
pub mod listeners;
mod manager;
mod models;
mod provider;
mod support;
mod traits;

pub use config::{RequestsConfig, Ttl};
pub use contract::RequestsApi;
pub use data::NewRequest;
pub use enums::Status;
/// Re-exported for [`Status`]'s `label()` and `options()`, so hosts need no enums line.
pub use enums_for_rust_laravel::Helpers;
pub use error::RequestsError;
pub use fake::{RecordedDecision, RequestsFake};
pub use helper::{PendingRequest, make, requests};
pub use keys::{ApproverKey, HostKey, RequestId, host_key_type, parse_request_id, primary_key_type};
pub use manager::RequestsManager;
pub use models::{Request, RequestFactory};
/// Re-exported: authors, actors and approvers are named as `ModelRef`s, so hosts need no toolkit line.
pub use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
pub use provider::RequestsServiceProvider;
pub use traits::HasRequests;

/// The translation namespace: `requests::messages.request_already_resolved`.
pub const NAMESPACE: &str = "requests";
