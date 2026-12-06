//! Expiring due requests: the sweep and the `requests:expire` command (the PHP
//! `ExpireDueRequestsTest` and `ExpireRequestsCommandTest`).

// Integer keys; `tests/string_keys.rs` covers the `uuid-*` / `ulid-*` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use approvals_for_rust_laravel::{Approval, ApprovalStatus, Ask, GivesApprovals, approvals};
use laravel::event;
use laravel::testing::prelude::*;
use requests_for_rust_laravel::actions::ExpireDueRequests;
use requests_for_rust_laravel::events::RequestExpired;
use requests_for_rust_laravel::{Request, Status, make, requests};

use common::{fresh, latest_round, r, user};

async fn due(count: usize) -> laravel::Result<Vec<Request>> {
    let mut created = Vec::new();
    for _ in 0..count {
        created.push(Request::factory().expired().create().await?);
    }
    Ok(created)
}

#[laravel::test(app = common::create)]
async fn expires_every_open_past_due_request_and_nothing_else(app: Application) -> laravel::Result<()> {
    let start = common::at("2026-10-01T12:00:00Z");
    app.travel_to(start);
    let past = common::plus_minutes(start, -60);
    let due = make().expires_at(past).create().await?;
    let future = make().expires_at(common::plus_minutes(start, 60)).create().await?;
    let undated = make().create().await?;
    let approved = Request::factory().approved().create().await?;
    let mut approved_past = approved.clone();
    laravel::model::update!(approved_past { expires_at: Some(past) }).await?;
    let mut trashed = make().expires_at(past).create().await?;
    trashed.trash().await?;
    let events = event::fake().only::<RequestExpired>();

    assert_eq!(requests().await?.expire_due(false, 500).await?, 1);

    assert_eq!(fresh(&due).await?.status, Status::Expired);
    for open in [&future, &undated, &trashed] {
        assert_eq!(fresh(open).await?.status, Status::New);
    }
    assert_eq!(fresh(&approved).await?.status, Status::Approved);
    events.assert_dispatched_times::<RequestExpired>(1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn only_counts_on_a_dry_run(_app: Application) -> laravel::Result<()> {
    let requests_due = due(2).await?;
    let events = event::fake().only::<RequestExpired>();

    assert_eq!(requests().await?.expire_due(true, 500).await?, 2);

    for request in &requests_due {
        assert_eq!(fresh(request).await?.status, Status::New);
    }
    events.assert_not_dispatched::<RequestExpired>();
    Ok(())
}

#[laravel::test(app = common::create)]
async fn walks_every_chunk_clamping_a_zero_chunk_to_one(_app: Application) -> laravel::Result<()> {
    due(5).await?;

    assert_eq!(ExpireDueRequests::new().execute(false, 2).await?, 5);
    due(3).await?;
    assert_eq!(ExpireDueRequests::new().execute(false, 0).await?, 3);
    assert_eq!(Request::query().filter(Request::expired()).count().await?, 0);
    assert_eq!(
        Request::query()
            .filter(Request::with_status(Status::Expired))
            .count()
            .await?,
        8
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn closes_the_round_of_every_request_it_expires(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let request = make()
        .require_approvals_from([r(&ada)])
        .expires_at(common::plus_minutes(laravel::now().timestamp(), -60))
        .create()
        .await?;

    requests().await?.expire_due(false, 500).await?;

    assert_eq!(latest_round(&request).await?.status, ApprovalStatus::Expired);
    assert!(ada.approve(&request.model_ref(), None).await.is_err());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn reports_zero_when_nothing_is_due(_app: Application) -> laravel::Result<()> {
    make().create().await?;
    assert_eq!(requests().await?.expire_due(false, 500).await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_command_expires_due_requests(app: Application) -> laravel::Result<()> {
    let requests_due = due(3).await?;
    let open = make().create().await?;

    app.command("requests:expire --dry-run")
        .await
        .assert_successful()
        .assert_output_contains("Would expire 3 request(s).");
    assert_eq!(fresh(&requests_due[0]).await?.status, Status::New);

    app.command("requests:expire --chunk=2")
        .await
        .assert_successful()
        .assert_output_contains("Expired 3 request(s).");
    for request in &requests_due {
        assert_eq!(fresh(request).await?.status, Status::Expired);
    }
    assert_eq!(fresh(&open).await?.status, Status::New);

    app.command("requests:expire --chunk=-5")
        .await
        .assert_successful()
        .assert_output_contains("Expired 0 request(s).");
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_command_lapses_only_the_decisions_on_requests(app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    let request = make().require_approvals_from([r(&ada), r(&bob)]).create().await?;
    let engine = approvals().await?;
    let on_request = engine
        .ask(Ask::new(request.model_ref(), r(&ada)).expires_in(60))
        .await?;
    let elsewhere = engine.ask(Ask::new(r(&bob), r(&ada)).expires_in(60)).await?;
    app.travel(2.minutes());

    app.command("requests:expire")
        .await
        .assert_successful()
        .assert_output_contains("Expired 0 request(s).")
        .assert_output_contains("Lapsed 1 expired approval decision(s).");

    let status = |id: i64| async move {
        Approval::query()
            .find(id)
            .await
            .map(|approval| approval.map(|approval| approval.status))
    };
    assert_eq!(status(on_request.id).await?, Some(ApprovalStatus::Expired));
    assert_eq!(status(elsewhere.id).await?, Some(ApprovalStatus::Pending));
    Ok(())
}
