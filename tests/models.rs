//! The model, its scopes and factory, the status enum, the author trait and the helper (the PHP
//! `RequestScopesTest`, `RequestTest`, `RequestFactoryTest`, `StatusTest`, `HasRequestsTest`,
//! `RequestBuilderTest`, `RequestManagerTest`).

// Integer keys; `tests/string_keys.rs` covers the `uuid-*` / `ulid-*` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use enums_for_rust_laravel::Helpers;
use laravel::testing::prelude::*;
use requests_for_rust_laravel::{
    HasRequests, NewRequest, Request, RequestsApi, RequestsManager, Status, make, requests,
};
use serde_json::json;

use common::{r, user};

#[laravel::test(app = common::create)]
async fn the_scopes_select_by_status_author_and_deadline(app: Application) -> laravel::Result<()> {
    let start = common::at("2026-10-01T12:00:00Z");
    app.travel_to(start);
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    for status in Status::ALL {
        Request::factory().status(status).authored_by(&r(&ada)).create().await?;
    }
    let due = Request::factory().expired().create().await?;
    Request::factory().pending().authored_by(&r(&bob)).create().await?;

    let count = |condition| async move { Request::query().filter(condition).count().await };
    assert_eq!(count(Request::pending()).await?, 3);
    assert_eq!(count(Request::approved()).await?, 1);
    assert_eq!(count(Request::rejected()).await?, 1);
    assert_eq!(count(Request::cancelled()).await?, 1);
    assert_eq!(count(Request::with_status(Status::Expired)).await?, 1);
    assert_eq!(count(Request::expired()).await?, 1);
    assert_eq!(
        count(Request::expiring_before(common::plus_minutes(start, -48 * 60))).await?,
        0
    );
    assert_eq!(count(Request::authored_by(&r(&ada))).await?, 5);
    assert_eq!(
        count(Request::authored_by(
            &package_toolkit_for_rust_laravel::reference::ModelRef::new("user", "x")
        ))
        .await?,
        0
    );
    assert!(due.is_expired());
    assert_eq!(due.expires_at, Some(common::plus_minutes(start, -24 * 60)));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn soft_deletes_like_the_php_twin(_app: Application) -> laravel::Result<()> {
    let mut request = make().create().await?;

    request.trash().await?;
    assert!(request.trashed());
    assert_eq!(Request::query().filter(Request::kept()).count().await?, 0);
    assert_eq!(Request::query().filter(Request::only_trashed()).count().await?, 1);

    request.restore().await?;
    assert!(!request.trashed());
    assert_eq!(Request::query().filter(Request::kept()).count().await?, 1);

    request.force_delete().await?;
    assert_eq!(Request::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_model_answers_about_itself(app: Application) -> laravel::Result<()> {
    let start = common::at("2026-10-01T12:00:00Z");
    app.travel_to(start);
    let ada = user("ada").await?;
    let request = Request::factory().pending().requiring([ada.id, 7]).create().await?;

    assert_eq!(request.required_approver_ids(), vec![ada.id, 7]);
    assert_eq!(request.author(), None);
    assert_eq!(
        request.model_ref(),
        package_toolkit_for_rust_laravel::reference::ModelRef::new("request", request.id)
    );
    assert!(!request.is_expired());
    let mut dated = request.clone();
    dated.expires_at = Some(start);
    assert!(!dated.is_expired_at(start));
    assert!(dated.is_expired_at(common::plus_minutes(start, 1)));
    dated.status = Status::Approved;
    assert!(!dated.is_expired_at(common::plus_minutes(start, 1)));
    let made = Request::factory().create().await?;
    assert!(made.title.is_some() && made.r#type.is_some() && made.description.is_some());
    Ok(())
}

#[test]
#[should_panic(expected = "the author columns hold integer keys")]
fn the_factory_refuses_a_string_keyed_author() {
    let _ = Request::factory().authored_by(&package_toolkit_for_rust_laravel::reference::ModelRef::new("user", "x"));
}

// The labels need the application's translator; the test macro takes async functions only.
#[allow(clippy::unused_async)]
#[laravel::test(app = common::create)]
async fn the_status_enum_matches_the_php_twin(_app: Application) -> laravel::Result<()> {
    assert_eq!(Status::default(), Status::New);
    assert_eq!(Status::ALL.len(), 5);
    assert_eq!(Status::Cancelled.to_string(), "Cancelled");
    assert_eq!(Status::New.label(), "New");
    assert!(Status::Cancelled.is_terminal() && Status::Expired.is_terminal() && !Status::New.is_terminal());
    assert!(Status::New.is_open() && !Status::Approved.is_open());
    assert!(Status::Rejected.can_transition_to(Status::New));
    assert!(!Status::Rejected.can_transition_to(Status::Approved));
    assert_eq!(Status::Cancelled.allowed_transitions(), &[]);
    assert_eq!(serde_json::to_value(Status::Approved)?, json!("Approved"));
    assert_eq!(serde_json::from_value::<Status>(json!("Expired"))?, Status::Expired);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_author_reads_and_starts_its_requests(_app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    let first = ada.make_request().title("First").create().await?;
    let second = ada.make_request().create().await?;
    bob.make_request().create().await?;
    let api = requests().await?;
    api.approve(&first, &r(&bob), None).await?;
    api.reject(&second, &r(&bob), None).await?;
    let third = ada.make_request().create().await?;

    let ids = |requests: Vec<Request>| requests.iter().map(|request| request.id).collect::<Vec<_>>();
    assert_eq!(ids(ada.authored_requests().await?), vec![first.id, second.id, third.id]);
    assert_eq!(ids(ada.open_requests().await?), vec![third.id]);
    assert_eq!(ids(ada.approved_requests().await?), vec![first.id]);
    assert_eq!(ids(ada.rejected_requests().await?), vec![second.id]);
    assert_eq!(first.author(), Some(r(&ada)));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_builder_carries_every_setting(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let at = common::at("2026-10-01T12:00:00Z");
    let builder = make()
        .status(Status::Approved)
        .author(r(&ada))
        .kind("leave")
        .title("t")
        .description("d")
        .meta(json!([1]))
        .require_approvals_from([r(&ada)])
        .rule(approvals_for_rust_laravel::ApprovalRule::Any)
        .quorum(1)
        .reject_on_stage_rejection(false)
        .workflow("w")
        .stage_approvers([vec![r(&ada)]])
        .expires_at(at);
    let expected = NewRequest::new()
        .status(Status::Approved)
        .author(r(&ada))
        .kind("leave")
        .title("t")
        .description("d")
        .meta(json!([1]))
        .require_approvals_from([r(&ada)])
        .rule(approvals_for_rust_laravel::ApprovalRule::Any)
        .quorum(1)
        .reject_on_stage_rejection(false)
        .workflow("w")
        .stage_approvers([vec![r(&ada)]])
        .expires_at(at);
    assert_eq!(builder.input(), &expected);
    assert_eq!(builder.into_input(), expected);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_manager_is_injectable(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let manager = RequestsManager;
    let request = manager.create(NewRequest::new().author(r(&ada))).await?;

    assert_eq!(manager.authored_by(&r(&ada), Some(Status::New)).await?.len(), 1);
    assert_eq!(manager.authored_by(&r(&ada), Some(Status::Approved)).await?.len(), 0);
    assert!(manager.can_transition(&request, Status::Cancelled));
    Ok(())
}
