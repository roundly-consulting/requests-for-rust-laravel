//! A listener that fails after a write committed (approvals' `ApprovalRoundOpened`, a host
//! listener on the request model) is reported, never returned: the write is stored, so a caller
//! must not retry it, and the package's own after-write events still fire.

// Integer keys; `tests/string_keys.rs` covers the `uuid-*` / `ulid-*` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use approvals_for_rust_laravel::ApprovalRequest;
use approvals_for_rust_laravel::events::ApprovalRoundOpened;
use laravel::event::{self, Event};
use laravel::model::Updated;
use laravel::testing::prelude::*;
use requests_for_rust_laravel::events::{ApprovalRevoked, RequestCancelled, RequestCreated, RequestStatusChanged};
use requests_for_rust_laravel::{Request, Status, make, requests};

use common::{r, round_count, user};

async fn round_listener_fails(_event: Event<ApprovalRoundOpened>) -> laravel::Result<()> {
    Err(laravel::Error::msg("notifying the approvers failed"))
}

fn failing_round_listener() -> Application {
    common::configure()
        .with_events(|events, _| {
            events.listen(round_listener_fails);
        })
        .create()
}

#[laravel::test(app = failing_round_listener)]
async fn a_failing_round_listener_never_fails_a_stored_request(_app: Application) -> laravel::Result<()> {
    let boss = user("boss").await?;
    let events = event::fake().only::<RequestCreated>();

    let first = make().require_approvals_from([r(&boss)]).create().await?;
    let second = make().require_approvals_from([r(&boss)]).create().await?;

    assert_ne!(first.id, second.id);
    assert_eq!(Request::query().count().await?, 2);
    assert_eq!(ApprovalRequest::query().count().await?, 2);
    events.assert_dispatched_times::<RequestCreated>(2);
    Ok(())
}

#[laravel::test(app = failing_round_listener)]
async fn a_reopen_whose_new_round_listener_fails_still_reopens(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let request = make().require_approvals_from([r(&ada)]).create().await?;
    let api = requests().await?;
    assert_eq!(api.approve(&request, &r(&ada), None).await?.status, Status::Approved);
    let events = event::fake().only::<ApprovalRevoked>().only::<RequestStatusChanged>();

    let reopened = api.reopen(&request, &r(&ada), None).await?;

    assert_eq!(reopened.status, Status::New);
    assert_eq!(round_count(&request).await?, 2);
    events.assert_dispatched_times::<ApprovalRevoked>(1);
    events.assert_dispatched_times::<RequestStatusChanged>(1);
    Ok(())
}

async fn host_listener_fails(_event: Event<Updated<Request>>) -> laravel::Result<()> {
    Err(laravel::Error::msg("host listener failed"))
}

fn failing_host_listener() -> Application {
    common::configure()
        .with_events(|events, _| {
            events.listen(host_listener_fails);
        })
        .create()
}

#[laravel::test(app = failing_host_listener)]
async fn a_failing_host_listener_never_fails_a_stored_cancel(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let request = make().require_approvals_from([r(&ada)]).create().await?;
    let events = event::fake().only::<RequestCancelled>();

    let cancelled = requests().await?.cancel(&request).await?;

    assert_eq!(cancelled.status, Status::Cancelled);
    assert_eq!(common::fresh(&request).await?.status, Status::Cancelled);
    events.assert_dispatched_times::<RequestCancelled>(1);
    Ok(())
}
