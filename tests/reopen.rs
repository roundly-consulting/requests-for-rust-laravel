//! Reopening a decided or expired request (the PHP `ReopenRequestTest`).

// Integer keys; `tests/string_keys.rs` covers the `uuid-*` / `ulid-*` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use approvals_for_rust_laravel::{
    ApprovalRule, ApprovalStatus, ApprovalsError, GivesApprovals, RequiresApproval, StageDefinition,
};
use laravel::event;
use laravel::testing::prelude::*;
use requests_for_rust_laravel::events::{ApprovalRevoked, RequestStatusChanged};
use requests_for_rust_laravel::{RequestsError, Status, make, requests};

use common::{fresh, latest_round, r, round_count, user};

const WORKFLOWS: &str = r#"{
    "payout": {"rule": "any", "required_approvers": 1},
    "release": {"stages": [
        {"rule": "unanimous", "required_approvers": 1, "name": "engineering"},
        {"rule": "any", "required_approvers": 1, "name": "product"}
    ]}
}"#;

const EXPIRING_WORKFLOWS: &str = r#"{
    "payout": {"rule": "any", "required_approvers": 1, "expiry": 3600},
    "release": {"expiry": 3600, "stages": [
        {"rule": "unanimous", "required_approvers": 1, "name": "engineering"},
        {"rule": "any", "required_approvers": 1, "name": "product"}
    ]}
}"#;

fn with_workflows() -> Application {
    common::create_with(&[("APPROVALS_WORKFLOWS", WORKFLOWS)])
}

fn with_expiring_workflows() -> Application {
    common::create_with(&[("APPROVALS_WORKFLOWS", EXPIRING_WORKFLOWS)])
}

fn with_default_ttl() -> Application {
    common::create_with(&[("REQUESTS_DEFAULT_TTL", "60")])
}

fn gated() -> Application {
    common::create_gated(&[])
}

fn gated_on_reopen() -> Application {
    common::create_gated(&[("APPROVALS_AUTHORIZATION_ABILITY", "reopen-request")])
}

#[laravel::test(app = common::create)]
async fn re_approves_an_approved_request_after_a_reopen(_app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    let request = make().require_approvals_from([r(&ada), r(&bob)]).create().await?;
    let api = requests().await?;
    api.approve(&request, &r(&ada), None).await?;
    assert_eq!(api.approve(&request, &r(&bob), None).await?.status, Status::Approved);

    let reopened = api.reopen(&request, &r(&ada), None).await?;

    assert_eq!(reopened.status, Status::New);
    assert_eq!(request.current_approval_status().await?, ApprovalStatus::Pending);
    assert_eq!(round_count(&request).await?, 2);
    // A fresh round: the earlier decisions don't carry over.
    assert_eq!(api.approve(&request, &r(&ada), None).await?.status, Status::New);
    assert_eq!(api.approve(&request, &r(&bob), None).await?.status, Status::Approved);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn keeps_the_approvers_and_rule_on_the_reopened_round(_app: Application) -> laravel::Result<()> {
    let (a, b, c, mallory) = (user("a").await?, user("b").await?, user("c").await?, user("m").await?);
    let request = make()
        .require_approvals_from([r(&a), r(&b), r(&c)])
        .rule(ApprovalRule::Quorum)
        .quorum(2)
        .create()
        .await?;
    let api = requests().await?;
    api.reject(&request, &r(&a), None).await?;
    assert_eq!(api.reject(&request, &r(&b), None).await?.status, Status::Rejected);

    api.reopen(&request, &r(&a), None).await?;

    let round = latest_round(&request).await?;
    assert_eq!(round.rule, ApprovalRule::Quorum);
    assert_eq!(round.quorum, Some(2));
    assert_eq!(round.required_approvers, Some(3));
    let outsider = api.approve(&request, &r(&mallory), None).await;
    assert!(matches!(
        outsider.as_ref().map_err(RequestsError::approvals),
        Err(Some(ApprovalsError::NotAnApprover { .. }))
    ));
    api.approve(&request, &r(&b), None).await?;
    assert_eq!(api.approve(&request, &r(&c), None).await?.status, Status::Approved);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn replays_a_staged_pipeline(_app: Application) -> laravel::Result<()> {
    let (manager, finance) = (user("manager").await?, user("finance").await?);
    let request = make()
        .stages([
            StageDefinition::new([r(&manager)]).named("manager"),
            StageDefinition::new([r(&finance)]).named("finance"),
        ])
        .reject_on_stage_rejection(false)
        .create()
        .await?;
    let api = requests().await?;
    api.approve(&request, &r(&manager), None).await?;
    assert_eq!(
        api.approve(&request, &r(&finance), None).await?.status,
        Status::Approved
    );

    api.reopen(&request, &r(&manager), None).await?;

    let round = latest_round(&request).await?;
    assert!(round.staged);
    assert!(!round.reject_on_stage_rejection);
    assert_eq!(
        request.current_stage().await?.and_then(|stage| stage.name).as_deref(),
        Some("manager")
    );
    assert!(api.approve(&request, &r(&finance), None).await.is_err());
    api.approve(&request, &r(&manager), None).await?;
    assert_eq!(
        api.approve(&request, &r(&finance), None).await?.status,
        Status::Approved
    );
    Ok(())
}

#[laravel::test(app = with_workflows)]
async fn replays_a_workflow_preset(_app: Application) -> laravel::Result<()> {
    let (a, b) = (user("a").await?, user("b").await?);
    let api = requests().await?;

    let flat = make()
        .workflow("payout")
        .require_approvals_from([r(&a)])
        .create()
        .await?;
    api.approve(&flat, &r(&a), None).await?;
    api.reopen(&flat, &r(&a), None).await?;
    assert_eq!(latest_round(&flat).await?.workflow.as_deref(), Some("payout"));
    assert!(api.approve(&flat, &r(&b), None).await.is_err());
    assert_eq!(api.approve(&flat, &r(&a), None).await?.status, Status::Approved);

    let staged = make()
        .workflow("release")
        .stage_approvers([vec![r(&a)], vec![r(&b)]])
        .create()
        .await?;
    api.approve(&staged, &r(&a), None).await?;
    api.approve(&staged, &r(&b), None).await?;
    api.reopen(&staged, &r(&b), None).await?;
    assert_eq!(
        staged.current_stage().await?.and_then(|stage| stage.name).as_deref(),
        Some("engineering")
    );
    api.approve(&staged, &r(&a), None).await?;
    assert_eq!(api.approve(&staged, &r(&b), None).await?.status, Status::Approved);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn keeps_the_open_round_when_an_open_request_is_reopened(_app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    let request = make().require_approvals_from([r(&ada), r(&bob)]).create().await?;
    let api = requests().await?;
    api.approve(&request, &r(&ada), None).await?;
    api.approve(&request, &r(&bob), None).await?;
    api.reopen(&request, &r(&ada), None).await?;
    api.approve(&request, &r(&ada), None).await?;

    // Ada withdraws her decision on the open round; nothing new opens.
    api.reopen(&request, &r(&ada), None).await?;

    assert_eq!(round_count(&request).await?, 2);
    assert_eq!(
        request.approval_progress().await?.map(|progress| progress.approved),
        Some(0)
    );
    assert_eq!(api.approve(&request, &r(&bob), None).await?.status, Status::New);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn opens_no_round_for_a_request_without_approvers(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let request = make().create().await?;
    let api = requests().await?;
    api.approve(&request, &r(&ada), None).await?;

    assert_eq!(api.reopen(&request, &r(&ada), None).await?.status, Status::New);
    assert_eq!(round_count(&request).await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn refuses_to_reopen_when_an_approver_is_gone(_app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    let request = make().require_approvals_from([r(&ada), r(&bob)]).create().await?;
    let api = requests().await?;
    api.approve(&request, &r(&ada), None).await?;
    api.approve(&request, &r(&bob), None).await?;
    let bob_ref = r(&bob);
    bob.delete().await?;

    let refused = api.reopen(&request, &r(&ada), None).await;

    match refused {
        Err(error @ RequestsError::ApproverMissing { .. }) => assert!(
            error
                .to_string()
                .contains(&format!("approver user #{} no longer exists", bob_ref.id)),
            "{error}"
        ),
        other => panic!("expected ApproverMissing, got {other:?}"),
    }
    // Nothing moved: the reopen ran as one unit.
    assert_eq!(fresh(&request).await?.status, Status::Approved);
    assert_eq!(round_count(&request).await?, 1);
    assert!(ada.has_approved(&request.model_ref()).await?);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_trashed_approver_is_gone_too(_app: Application) -> laravel::Result<()> {
    let (ada, mut bob) = (user("ada").await?, user("bob").await?);
    let request = make().require_approvals_from([r(&bob)]).create().await?;
    let api = requests().await?;
    api.approve(&request, &r(&bob), None).await?;
    laravel::model::update!(bob {
        deleted_at: Some(laravel::now().timestamp())
    })
    .await?;

    assert!(matches!(
        api.reopen(&request, &r(&ada), None).await,
        Err(RequestsError::ApproverMissing { .. })
    ));
    Ok(())
}

fn unregistered() -> Application {
    common::configure_with(requests_for_rust_laravel::RequestsServiceProvider::new(), &[]).create()
}

#[laravel::test(app = unregistered)]
async fn an_unregistered_approver_type_counts_as_existing(_app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    let request = make().require_approvals_from([r(&bob)]).create().await?;
    let api = requests().await?;
    api.approve(&request, &r(&bob), None).await?;
    bob.delete().await?;

    assert_eq!(api.reopen(&request, &r(&ada), None).await?.status, Status::New);
    assert_eq!(round_count(&request).await?, 2);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn announces_nothing_when_nothing_changed(_app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    let request = make().require_approvals_from([r(&ada), r(&bob)]).create().await?;
    let events = event::fake().only::<ApprovalRevoked>().only::<RequestStatusChanged>();

    assert_eq!(
        requests().await?.reopen(&request, &r(&ada), None).await?.status,
        Status::New
    );

    events.assert_not_dispatched::<ApprovalRevoked>();
    events.assert_not_dispatched::<RequestStatusChanged>();
    Ok(())
}

#[laravel::test(app = common::create)]
async fn announces_a_withdrawal_on_an_open_round(_app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    let request = make().require_approvals_from([r(&ada), r(&bob)]).create().await?;
    let api = requests().await?;
    api.approve(&request, &r(&ada), None).await?;
    let events = event::fake().only::<ApprovalRevoked>().only::<RequestStatusChanged>();

    api.reopen(&request, &r(&ada), None).await?;

    events.assert_dispatched_times::<ApprovalRevoked>(1);
    events.assert_not_dispatched::<RequestStatusChanged>();
    Ok(())
}

#[laravel::test(app = common::create)]
async fn announces_a_reopen_after_a_closed_round_once(_app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    let request = make().require_approvals_from([r(&ada), r(&bob)]).create().await?;
    let api = requests().await?;
    api.approve(&request, &r(&ada), None).await?;
    api.approve(&request, &r(&bob), None).await?;
    let events = event::fake().only::<ApprovalRevoked>().only::<RequestStatusChanged>();

    api.reopen(&request, &r(&ada), None).await?;

    events.assert_dispatched_times::<ApprovalRevoked>(1);
    events.assert_dispatched_times::<RequestStatusChanged>(1);
    events.assert_dispatched_where::<RequestStatusChanged>(|changed| changed.request.status == Status::New);
    Ok(())
}

#[laravel::test(app = gated)]
async fn refuses_a_reopen_the_decision_gate_denies(app: Application) -> laravel::Result<()> {
    let (ada, mallory) = (user("ada").await?, user("mallory").await?);
    common::gate(&app, "decide-approval", vec![r(&mallory)]);
    let request = make().require_approvals_from([r(&ada)]).create().await?;
    let api = requests().await?;
    api.reject(&request, &r(&ada), None).await?;
    let events = event::fake().only::<ApprovalRevoked>();

    let refused = api.reopen(&request, &r(&mallory), None).await;

    assert!(matches!(
        refused.as_ref().map_err(RequestsError::approvals),
        Err(Some(ApprovalsError::NotAuthorized(actor))) if *actor == r(&mallory)
    ));
    assert_eq!(fresh(&request).await?.status, Status::Rejected);
    assert_eq!(round_count(&request).await?, 1);
    events.assert_not_dispatched::<ApprovalRevoked>();

    assert_eq!(api.reopen(&request, &r(&ada), None).await?.status, Status::New);
    assert_eq!(round_count(&request).await?, 2);
    Ok(())
}

#[laravel::test(app = gated_on_reopen)]
async fn asks_the_configured_ability_on_reopen(app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let request = make().require_approvals_from([r(&ada)]).create().await?;
    let api = requests().await?;
    let bob = user("bob").await?;
    // The gate knows only `reopen-request` (approvals asks it too), and denies bob.
    common::gate(&app, "reopen-request", vec![r(&bob)]);
    api.approve(&request, &r(&ada), None).await?;

    assert!(api.reopen(&request, &r(&bob), None).await.is_err());
    assert_eq!(fresh(&request).await?.status, Status::Approved);
    assert_eq!(api.reopen(&request, &r(&ada), None).await?.status, Status::New);
    Ok(())
}

#[laravel::test(app = gated)]
async fn falls_back_to_decide_approval_when_no_ability_is_set(app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let request = make().require_approvals_from([r(&ada)]).create().await?;
    let api = requests().await?;
    api.approve(&request, &r(&ada), None).await?;
    // A gate that knows only another ability denies the default `decide-approval`.
    common::gate(&app, "reopen-request", Vec::new());

    assert!(api.reopen(&request, &r(&ada), None).await.is_err());
    assert_eq!(fresh(&request).await?.status, Status::Approved);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn gives_the_reopened_round_the_request_deadline(app: Application) -> laravel::Result<()> {
    let start = common::at("2026-10-01T12:00:00Z");
    app.travel_to(start);
    let (ada, manager) = (user("ada").await?, user("manager").await?);
    let week = common::plus_minutes(start, 7 * 24 * 60);
    let api = requests().await?;

    let flat = make()
        .require_approvals_from([r(&ada)])
        .expires_at(week)
        .create()
        .await?;
    api.approve(&flat, &r(&ada), None).await?;
    api.reopen(&flat, &r(&ada), None).await?;

    let staged = make()
        .stages([StageDefinition::new([r(&manager)]).named("manager")])
        .expires_at(week)
        .create()
        .await?;
    api.approve(&staged, &r(&manager), None).await?;
    api.reopen(&staged, &r(&manager), None).await?;

    assert_eq!(latest_round(&flat).await?.expires_at, Some(week));
    assert_eq!(latest_round(&staged).await?.expires_at, Some(week));
    Ok(())
}

#[laravel::test(app = with_expiring_workflows)]
async fn gives_a_reopened_preset_round_the_request_deadline(app: Application) -> laravel::Result<()> {
    let start = common::at("2026-10-01T12:00:00Z");
    app.travel_to(start);
    let (a, b) = (user("a").await?, user("b").await?);
    let week = common::plus_minutes(start, 7 * 24 * 60);
    let api = requests().await?;
    let flat = make()
        .workflow("payout")
        .require_approvals_from([r(&a)])
        .expires_at(week)
        .create()
        .await?;
    let staged = make()
        .workflow("release")
        .stage_approvers([vec![r(&a)], vec![r(&b)]])
        .expires_at(week)
        .create()
        .await?;

    app.travel_to(common::plus_minutes(start, 24 * 60));
    api.approve(&flat, &r(&a), None).await?;
    api.reopen(&flat, &r(&a), None).await?;
    api.approve(&staged, &r(&a), None).await?;
    api.approve(&staged, &r(&b), None).await?;
    api.reopen(&staged, &r(&b), None).await?;

    assert_eq!(round_count(&flat).await?, 2);
    assert_eq!(latest_round(&flat).await?.expires_at, Some(week));
    assert_eq!(round_count(&staged).await?, 2);
    assert_eq!(latest_round(&staged).await?.expires_at, Some(week));
    Ok(())
}

#[laravel::test(app = with_expiring_workflows)]
async fn keeps_the_preset_expiry_without_a_request_deadline(app: Application) -> laravel::Result<()> {
    let start = common::at("2026-10-01T12:00:00Z");
    app.travel_to(start);
    let a = user("a").await?;
    let api = requests().await?;
    let flat = make()
        .workflow("payout")
        .require_approvals_from([r(&a)])
        .create()
        .await?;

    let later = common::plus_minutes(start, 30);
    app.travel_to(later);
    api.approve(&flat, &r(&a), None).await?;
    api.reopen(&flat, &r(&a), None).await?;

    assert_eq!(fresh(&flat).await?.expires_at, None);
    assert_eq!(
        latest_round(&flat).await?.expires_at,
        Some(common::plus_minutes(later, 60))
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn clears_a_passed_deadline_when_an_expired_request_is_reopened(app: Application) -> laravel::Result<()> {
    let start = common::at("2026-10-01T12:00:00Z");
    app.travel_to(start);
    let ada = user("ada").await?;
    let request = make()
        .require_approvals_from([r(&ada)])
        .expires_at(common::plus_minutes(start, 24 * 60))
        .create()
        .await?;
    app.travel_to(common::plus_minutes(start, 2 * 24 * 60));
    let api = requests().await?;
    assert_eq!(api.expire_due(false, 500).await?, 1);

    let reopened = api.reopen(&request, &r(&ada), None).await?;

    assert!(!reopened.is_expired());
    assert_eq!(fresh(&request).await?.expires_at, None);
    assert_eq!(latest_round(&request).await?.expires_at, None);
    assert_eq!(api.expire_due(false, 500).await?, 0);
    assert_eq!(api.approve(&request, &r(&ada), None).await?.status, Status::Approved);
    Ok(())
}

#[laravel::test(app = with_default_ttl)]
async fn restarts_the_default_ttl_when_an_expired_request_is_reopened(app: Application) -> laravel::Result<()> {
    let start = common::at("2026-10-01T12:00:00Z");
    app.travel_to(start);
    let ada = user("ada").await?;
    let request = make().require_approvals_from([r(&ada)]).create().await?;
    let later = common::plus_minutes(start, 2 * 24 * 60);
    app.travel_to(later);
    let api = requests().await?;
    api.expire_due(false, 500).await?;

    api.reopen(&request, &r(&ada), None).await?;

    let restarted = Some(common::plus_minutes(later, 60));
    assert_eq!(fresh(&request).await?.expires_at, restarted);
    assert_eq!(latest_round(&request).await?.expires_at, restarted);
    assert_eq!(api.expire_due(false, 500).await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn clears_a_deadline_that_passed_after_the_decision(app: Application) -> laravel::Result<()> {
    let start = common::at("2026-10-01T12:00:00Z");
    app.travel_to(start);
    let ada = user("ada").await?;
    let request = make()
        .require_approvals_from([r(&ada)])
        .expires_at(common::plus_minutes(start, 24 * 60))
        .create()
        .await?;
    let api = requests().await?;
    api.approve(&request, &r(&ada), None).await?;
    app.travel_to(common::plus_minutes(start, 2 * 24 * 60));

    let reopened = api.reopen(&request, &r(&ada), None).await?;

    assert!(!reopened.is_expired());
    assert_eq!(fresh(&request).await?.expires_at, None);
    assert_eq!(api.approve(&request, &r(&ada), None).await?.status, Status::Approved);
    Ok(())
}
