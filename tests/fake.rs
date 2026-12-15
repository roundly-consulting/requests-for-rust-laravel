//! The recording fake (the PHP `RequestsFakeTest`).

// Integer keys; `tests/string_keys.rs` covers the `uuid-*` / `ulid-*` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use std::sync::Arc;

use laravel::testing::prelude::*;
use requests_for_rust_laravel::{
    NewRequest, Request, RequestsApi, RequestsError, RequestsFake, Status, make, requests,
};

use common::{r, user};

fn fake(app: &Application) -> Arc<RequestsFake> {
    let fake = Arc::new(RequestsFake::new());
    app.swap_as(fake.clone() as Arc<dyn RequestsApi>);
    fake
}

#[laravel::test(app = common::create)]
async fn records_every_call_without_writing(app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    let stored = make().create().await?;
    let fake = fake(&app);
    fake.assert_nothing_created();
    fake.assert_nothing_approved();
    fake.assert_nothing_rejected();
    fake.assert_nothing_reopened();
    fake.assert_nothing_cancelled();
    fake.assert_nothing_expired();
    fake.assert_nothing_expired_due();

    let draft = make()
        .author(r(&ada))
        .title("Holiday")
        .require_approvals_from([r(&bob), r(&bob)])
        .create()
        .await?;
    assert_eq!(draft.id, -1);
    assert_eq!(draft.title.as_deref(), Some("Holiday"));
    assert_eq!(draft.required_approver_ids(), vec![bob.id]);
    fake.assert_created(None);
    fake.assert_created(Some(1));
    assert_eq!(fake.created()[0].title.as_deref(), Some("Holiday"));

    let api = requests().await?;
    let returned = api.approve(&stored, &r(&ada), Some("ok".to_owned())).await?;
    assert_eq!(returned.status, Status::New);
    fake.assert_approved(&stored, Some(&r(&ada)), Some("ok"));
    fake.assert_approved(&stored, None, None);
    api.reject(&stored, &r(&bob), None).await?;
    fake.assert_rejected(&stored, Some(&r(&bob)), None);
    api.reopen(&stored, &r(&ada), Some("again".to_owned())).await?;
    fake.assert_reopened(&stored, None, Some("again"));
    api.cancel(&stored).await?;
    fake.assert_cancelled(&stored);
    api.expire(&stored).await?;
    fake.assert_expired(&stored);
    assert_eq!(fake.approved().len(), 1);
    assert_eq!(fake.rejected().len(), 1);
    assert_eq!(fake.reopened().len(), 1);

    // Nothing was written.
    assert_eq!(Request::query().count().await?, 1);
    assert_eq!(common::fresh(&stored).await?.status, Status::New);
    assert_eq!(common::round_count(&stored).await?, 0);

    // The reads answer for real.
    assert!(api.can_transition(&stored, Status::Approved));
    assert_eq!(api.authored_by(&r(&ada), None).await?.len(), 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_sweep_only_counts(app: Application) -> laravel::Result<()> {
    let due = make()
        .expires_at(common::plus_minutes(laravel::now().timestamp(), -5))
        .create()
        .await?;
    let fake = fake(&app);

    assert_eq!(requests().await?.expire_due(false, 500).await?, 1);

    fake.assert_expired_due(None);
    fake.assert_expired_due(Some(false));
    assert_eq!(common::fresh(&due).await?.status, Status::New);
    requests().await?.expire_due(true, 500).await?;
    fake.assert_expired_due(Some(true));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_refused_input_is_recorded_then_refused(app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    let fake = fake(&app);

    let refused = requests()
        .await?
        .create(
            NewRequest::new()
                .require_approvals_from([r(&ada)])
                .stages([approvals_for_rust_laravel::StageDefinition::new([r(&bob)])]),
        )
        .await;

    assert!(matches!(refused, Err(RequestsError::MixedApprovers)));
    fake.assert_created(Some(1));
    Ok(())
}

#[test]
#[should_panic(expected = "Expected the request to be approved by the given actor with reason [ok].")]
fn a_missing_call_fails_the_assertion() {
    let fake = RequestsFake::new();
    fake.assert_approved(&Request::default(), Some(&r_static()), Some("ok"));
}

#[laravel::test(app = common::create)]
async fn every_negative_assertion_fails_once_the_call_happened(app: Application) -> laravel::Result<()> {
    let fake = fake(&app);
    let request = make().create().await?;
    let api = requests().await?;
    api.approve(&request, &r_static(), None).await?;
    api.reject(&request, &r_static(), None).await?;
    api.reopen(&request, &r_static(), None).await?;
    api.cancel(&request).await?;
    api.expire(&request).await?;
    api.expire_due(false, 1).await?;
    let checks: [Check; 9] = [
        ("created", |fake| fake.assert_nothing_created()),
        ("created twice", |fake| fake.assert_created(Some(2))),
        ("approved", |fake| fake.assert_nothing_approved()),
        ("rejected", |fake| fake.assert_nothing_rejected()),
        ("reopened", |fake| fake.assert_nothing_reopened()),
        ("cancelled", |fake| fake.assert_nothing_cancelled()),
        ("expired", |fake| fake.assert_nothing_expired()),
        ("expired_due", |fake| fake.assert_nothing_expired_due()),
        ("dry run", |fake| fake.assert_expired_due(Some(true))),
    ];
    for (name, check) in checks {
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(&fake))).is_err();
        assert!(failed, "{name}");
    }
    let empty = RequestsFake::new();
    let misses: [fn(&RequestsFake); 7] = [
        |fake| fake.assert_created(None),
        |fake| fake.assert_cancelled(&Request::default()),
        |fake| fake.assert_expired(&Request::default()),
        |fake| fake.assert_rejected(&Request::default(), None, None),
        |fake| fake.assert_reopened(&Request::default(), None, None),
        |fake| fake.assert_expired_due(None),
        |fake| fake.assert_expired_due(Some(false)),
    ];
    for check in misses {
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(&empty))).is_err());
    }
    Ok(())
}

/// A negative assertion and what it checks.
type Check = (&'static str, fn(&RequestsFake));

fn r_static() -> package_toolkit_for_rust_laravel::reference::ModelRef {
    package_toolkit_for_rust_laravel::reference::ModelRef::new("user", 1)
}

#[laravel::test(app = common::create)]
async fn tells_two_created_requests_apart(app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let fake = fake(&app);
    let first = make().title("first").create().await?;
    let second = make().title("second").create().await?;

    requests().await?.approve(&first, &r(&ada), None).await?;

    assert_ne!(first.id, second.id);
    fake.assert_approved(&first, Some(&r(&ada)), None);
    assert!(!fake.approved()[0].matches(&second, None, None));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_recorded_decision_matches_any_spelling_of_the_actors_key(app: Application) -> laravel::Result<()> {
    let bob = user("bob").await?;
    let request = make().create().await?;
    let fake = fake(&app);
    let by_text = package_toolkit_for_rust_laravel::reference::ModelRef::new(r(&bob).kind, bob.id.to_string());
    requests().await?.approve(&request, &by_text, None).await?;
    fake.assert_approved(&request, Some(&r(&bob)), None);
    Ok(())
}
