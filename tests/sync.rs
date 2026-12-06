//! The approvals engine moving requests (the PHP `SyncRequestStatusFromApprovalTest`).

// Integer keys; `tests/string_keys.rs` covers the `uuid-*` / `ulid-*` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use approvals_for_rust_laravel::{ApprovalStatus, Approve, Ask, Close, GivesApprovals, OpenRequest, Sweep, approvals};
use laravel::event;
use laravel::testing::prelude::*;
use requests_for_rust_laravel::events::{RequestCancelled, RequestExpired, RequestRejected, RequestStatusChanged};
use requests_for_rust_laravel::{Status, make, requests};

use common::{fresh, latest_round, r, user};

fn enforcing() -> Application {
    common::create_with(&[("REQUESTS_ENFORCE_TRANSITIONS", "true")])
}

#[laravel::test(app = common::create)]
async fn syncs_the_request_when_the_engine_resolves_it(_app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    let approved = make().require_approvals_from([r(&ada)]).create().await?;
    let rejected = make().require_approvals_from([r(&ada), r(&bob)]).create().await?;
    let events = event::fake().only::<RequestStatusChanged>().only::<RequestRejected>();

    ada.approve(&approved.model_ref(), None).await?;
    ada.approve(&rejected.model_ref(), None).await?;
    bob.reject(&rejected.model_ref(), Some("No".to_owned())).await?;

    assert_eq!(fresh(&approved).await?.status, Status::Approved);
    assert_eq!(fresh(&rejected).await?.status, Status::Rejected);
    events.assert_dispatched_times::<RequestStatusChanged>(2);
    events
        .assert_dispatched_where::<RequestRejected>(|event| event.request.id == rejected.id && event.actor == r(&bob));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn maps_a_cancelled_or_expired_round_and_announces_it(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let cancelled = make().require_approvals_from([r(&ada)]).create().await?;
    let expired = make().require_approvals_from([r(&ada)]).create().await?;
    let events = event::fake().only::<RequestCancelled>().only::<RequestExpired>();
    let engine = approvals().await?;

    engine.close(Close::new(cancelled.model_ref())).await?;
    engine
        .close(Close::new(expired.model_ref()).outcome(ApprovalStatus::Expired))
        .await?;

    assert_eq!(fresh(&cancelled).await?.status, Status::Cancelled);
    assert_eq!(fresh(&expired).await?.status, Status::Expired);
    events.assert_dispatched_where::<RequestCancelled>(|event| event.request.id == cancelled.id);
    events.assert_dispatched_where::<RequestExpired>(|event| event.request.id == expired.id);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn ignores_a_pending_round(_app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    let request = make().require_approvals_from([r(&ada), r(&bob)]).create().await?;
    let events = event::fake().only::<RequestStatusChanged>();

    ada.approve(&request.model_ref(), None).await?;

    assert_eq!(fresh(&request).await?.status, Status::New);
    events.assert_not_dispatched::<RequestStatusChanged>();
    Ok(())
}

#[laravel::test(app = common::create)]
async fn ignores_rounds_about_anything_but_a_request(_app: Application) -> laravel::Result<()> {
    let (ada, subject) = (user("ada").await?, user("subject").await?);
    let request = make().create().await?;
    // A round on a user that happens to share the request's key.
    let engine = approvals().await?;
    engine
        .open_request(OpenRequest::new(r(&subject)).from([r(&ada)]))
        .await?;
    let events = event::fake().only::<RequestStatusChanged>();

    engine.approve(Approve::new(r(&subject), r(&ada))).await?;

    assert_eq!(fresh(&request).await?.status, Status::New);
    events.assert_not_dispatched::<RequestStatusChanged>();
    Ok(())
}

#[laravel::test(app = enforcing)]
async fn respects_the_enforced_graph(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let request = make().require_approvals_from([r(&ada)]).create().await?;
    // Expired behind the round's back: expired → approved isn't in the graph.
    let mut stored = fresh(&request).await?;
    laravel::model::update!(stored {
        status: Status::Expired
    })
    .await?;
    let events = event::fake().only::<RequestStatusChanged>();

    ada.approve(&request.model_ref(), None).await?;

    assert_eq!(fresh(&request).await?.status, Status::Expired);
    events.assert_not_dispatched::<RequestStatusChanged>();
    Ok(())
}

#[laravel::test(app = common::create)]
async fn expires_the_request_when_its_round_lapses(app: Application) -> laravel::Result<()> {
    let start = common::at("2026-10-01T12:00:00Z");
    app.travel_to(start);
    let ada = user("ada").await?;
    let request = make()
        .require_approvals_from([r(&ada)])
        .expires_at(common::plus_minutes(start, 60))
        .create()
        .await?;
    app.travel_to(common::plus_minutes(start, 120));
    let events = event::fake().only::<RequestExpired>();

    let lapsed = approvals().await?.expire(Sweep::now()).await?;

    assert_eq!(lapsed, 1);
    assert_eq!(fresh(&request).await?.status, Status::Expired);
    assert_eq!(latest_round(&request).await?.status, ApprovalStatus::Expired);
    events.assert_dispatched_times::<RequestExpired>(1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn never_overwrites_a_cancel_that_landed_first(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let request = make().require_approvals_from([r(&ada)]).create().await?;
    let ask = approvals().await?.ask(Ask::new(request.model_ref(), r(&ada))).await?;
    requests().await?.cancel(&request).await?;

    // The round is closed with the request; a late answer changes nothing.
    assert!(ada.approve(&request.model_ref(), None).await.is_err());
    assert_eq!(fresh(&request).await?.status, Status::Cancelled);
    assert!(ask.id > 0);
    Ok(())
}
