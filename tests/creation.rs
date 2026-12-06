//! Creating requests and their approval rounds: details, deadlines, rules, declared approvers,
//! staged pipelines and workflow presets (the PHP `CreateRequestTest`, `ApprovalRulesTest`,
//! `NamedApproversTest`, `ApprovalPipelineTest`, `WorkflowPresetTest`).

// Integer keys; `tests/string_keys.rs` covers the `uuid-*` / `ulid-*` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use approvals_for_rust_laravel::{
    ApprovalRequest, ApprovalRule, ApprovalStatus, ApprovalsError, Approve, Delegate, GivesApprovals, RequiresApproval,
    StageDefinition, approvals,
};
use laravel::event;
use laravel::testing::prelude::*;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use requests_for_rust_laravel::actions::CreateRequest;
use requests_for_rust_laravel::events::RequestCreated;
use requests_for_rust_laravel::{NewRequest, Request, RequestsError, Status, make, requests};
use serde_json::json;

use common::{latest_round, r, round_count, user};

const WORKFLOWS: &str = r#"{
    "payout": {"rule": "any", "required_approvers": 1},
    "release": {"stages": [
        {"rule": "unanimous", "required_approvers": 1, "name": "engineering"},
        {"rule": "any", "required_approvers": 1, "name": "product"}
    ]},
    "timed": {"rule": "any", "required_approvers": 1, "expiry": 3600}
}"#;

fn with_workflows() -> Application {
    common::create_with(&[("APPROVALS_WORKFLOWS", WORKFLOWS)])
}

fn with_default_ttl() -> Application {
    common::create_with(&[("REQUESTS_DEFAULT_TTL", "1440")])
}

fn not_an_approver(result: &Result<Request, RequestsError>) -> bool {
    matches!(
        result.as_ref().map_err(RequestsError::approvals),
        Err(Some(ApprovalsError::NotAnApprover { .. }))
    )
}

#[laravel::test(app = common::create)]
async fn creates_a_request(_app: Application) -> laravel::Result<()> {
    let events = event::fake().only::<RequestCreated>();

    let request = make().create().await?;

    assert_eq!(request.status, Status::New);
    assert!(request.id > 0);
    assert_eq!(Request::query().count().await?, 1);
    assert_eq!(round_count(&request).await?, 0);
    events.assert_dispatched_where::<RequestCreated>(|created| created.request.id == request.id);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn creates_a_request_with_all_details(_app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);

    let request = requests()
        .await?
        .create(
            NewRequest::new()
                .status(Status::Approved)
                .author(r(&ada))
                .kind("leave")
                .title("Holiday")
                .description("Two weeks.")
                .meta(json!({ "days": 10 }))
                .require_approvals_from([r(&bob), r(&bob)]),
        )
        .await?;

    let stored = common::fresh(&request).await?;
    assert_eq!(stored.status, Status::Approved);
    assert_eq!(stored.author(), Some(r(&ada)));
    assert_eq!(stored.r#type.as_deref(), Some("leave"));
    assert_eq!(stored.title.as_deref(), Some("Holiday"));
    assert_eq!(stored.description.as_deref(), Some("Two weeks."));
    assert_eq!(stored.meta, Some(json!({ "days": 10 })));
    assert_eq!(stored.required_approver_ids(), vec![bob.id]);
    assert_eq!(latest_round(&request).await?.required_approvers, Some(1));
    Ok(())
}

#[laravel::test(app = with_default_ttl)]
async fn stamps_the_expiry_from_the_default_ttl(app: Application) -> laravel::Result<()> {
    let start = common::at("2026-10-01T12:00:00Z");
    app.travel_to(start);
    let ada = user("ada").await?;

    let defaulted = make().require_approvals_from([r(&ada)]).create().await?;
    let explicit = make().expires_at(common::plus_minutes(start, 5)).create().await?;

    let day = Some(common::plus_minutes(start, 24 * 60));
    assert_eq!(defaulted.expires_at, day);
    assert_eq!(latest_round(&defaulted).await?.expires_at, day);
    assert_eq!(explicit.expires_at, Some(common::plus_minutes(start, 5)));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn has_no_expiry_without_a_ttl(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let request = make().require_approvals_from([r(&ada)]).create().await?;

    assert_eq!(request.expires_at, None);
    assert_eq!(latest_round(&request).await?.expires_at, None);
    assert!(!request.is_expired());
    Ok(())
}

#[laravel::test(app = common::create)]
async fn truncates_an_explicit_expiry_to_the_second(_app: Application) -> laravel::Result<()> {
    let at = common::at("2026-10-01T12:00:00.750Z");
    let request = make().expires_at(at).create().await?;

    assert_eq!(request.expires_at, Some(common::at("2026-10-01T12:00:00Z")));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn resolves_on_a_quorum_before_every_approver_decides(_app: Application) -> laravel::Result<()> {
    let (a, b, c) = (user("a").await?, user("b").await?, user("c").await?);
    let request = make()
        .require_approvals_from([r(&a), r(&b), r(&c)])
        .rule(ApprovalRule::Quorum)
        .quorum(2)
        .create()
        .await?;
    let api = requests().await?;

    assert_eq!(api.approve(&request, &r(&a), None).await?.status, Status::New);
    assert_eq!(api.approve(&request, &r(&b), None).await?.status, Status::Approved);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn resolves_on_the_first_approval_under_the_any_rule(_app: Application) -> laravel::Result<()> {
    let (a, b) = (user("a").await?, user("b").await?);
    let request = make()
        .require_approvals_from([r(&a), r(&b)])
        .rule(ApprovalRule::Any)
        .create()
        .await?;

    assert_eq!(
        requests().await?.approve(&request, &r(&b), None).await?.status,
        Status::Approved
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn lets_a_weighted_approver_clear_the_threshold_alone(_app: Application) -> laravel::Result<()> {
    let (boss, clerk) = (user("boss").await?, user("clerk").await?);
    let request = make()
        .require_approvals_from([r(&boss), r(&clerk)])
        .rule(ApprovalRule::Weighted)
        .quorum(5)
        .create()
        .await?;

    assert_eq!(
        requests().await?.approve(&request, &r(&boss), None).await?.status,
        Status::Approved
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn defaults_to_a_unanimous_rule(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let request = make().require_approvals_from([r(&ada)]).create().await?;

    let round = latest_round(&request).await?;
    assert_eq!(round.rule, ApprovalRule::Unanimous);
    assert_eq!(round.subject_type.as_deref(), Some("request"));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn refuses_an_actor_who_is_not_a_declared_approver(_app: Application) -> laravel::Result<()> {
    let (ada, mallory) = (user("ada").await?, user("mallory").await?);
    let request = make().require_approvals_from([r(&ada)]).create().await?;
    let api = requests().await?;

    assert!(not_an_approver(&api.approve(&request, &r(&mallory), None).await));
    assert!(not_an_approver(&api.reject(&request, &r(&mallory), None).await));
    assert_eq!(common::fresh(&request).await?.status, Status::New);
    // Straight through the engine too.
    let direct = approvals()
        .await?
        .approve(Approve::new(request.model_ref(), r(&mallory)))
        .await;
    assert!(matches!(direct, Err(ApprovalsError::NotAnApprover { .. })));
    assert_eq!(api.approve(&request, &r(&ada), None).await?.status, Status::Approved);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_raw_action_names_the_approvers(_app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    let request = CreateRequest::new()
        .execute(NewRequest::new().require_approvals_from([r(&ada), r(&bob)]))
        .await?;

    let round = latest_round(&request).await?;
    assert_eq!(round.named_approvers().len(), 2);
    assert_eq!(request.required_approver_ids(), vec![ada.id, bob.id]);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn lets_a_delegate_decide_for_a_declared_approver(_app: Application) -> laravel::Result<()> {
    let (ada, deputy) = (user("ada").await?, user("deputy").await?);
    approvals().await?.delegate(Delegate::new(r(&ada), r(&deputy))).await?;
    let request = make().require_approvals_from([r(&ada)]).create().await?;

    assert_eq!(
        requests().await?.approve(&request, &r(&deputy), None).await?.status,
        Status::Approved
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn refuses_an_outsider_on_a_staged_pipeline(_app: Application) -> laravel::Result<()> {
    let (manager, mallory) = (user("manager").await?, user("mallory").await?);
    let request = make()
        .stages([StageDefinition::new([r(&manager)]).named("manager")])
        .create()
        .await?;

    assert!(requests().await?.approve(&request, &r(&mallory), None).await.is_err());
    assert_eq!(common::fresh(&request).await?.status, Status::New);
    Ok(())
}

#[laravel::test(app = with_workflows)]
async fn refuses_an_outsider_on_a_workflow_preset(_app: Application) -> laravel::Result<()> {
    let (a, mallory) = (user("a").await?, user("mallory").await?);
    let request = make()
        .workflow("payout")
        .require_approvals_from([r(&a)])
        .create()
        .await?;

    assert!(not_an_approver(
        &requests().await?.approve(&request, &r(&mallory), None).await
    ));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn leaves_no_request_behind_when_its_round_cannot_open(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;

    let refused = make()
        .workflow("missing")
        .require_approvals_from([r(&ada)])
        .create()
        .await;

    assert!(matches!(refused, Err(RequestsError::Approvals(_))));
    assert_eq!(Request::query().count().await?, 0);
    assert_eq!(ApprovalRequest::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn refuses_flat_approvers_mixed_with_stages(_app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);

    let refused = make()
        .require_approvals_from([r(&ada)])
        .stages([StageDefinition::new([r(&bob)])])
        .create()
        .await;

    match refused {
        Err(error @ RequestsError::MixedApprovers) => assert_eq!(
            error.to_string(),
            "An approval request takes either flat approvers (from()) or stages (stages()), not both."
        ),
        other => panic!("expected MixedApprovers, got {other:?}"),
    }
    assert_eq!(Request::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn refuses_a_string_keyed_approver_or_author(_app: Application) -> laravel::Result<()> {
    let odd = ModelRef::new("user", "abc");

    assert!(matches!(
        make().require_approvals_from([odd.clone()]).create().await,
        Err(RequestsError::UnsupportedKey(reference)) if reference == odd
    ));
    assert!(matches!(
        make().author(odd.clone()).create().await,
        Err(RequestsError::UnsupportedKey(_))
    ));
    assert!(matches!(
        make().stages([StageDefinition::new([odd])]).create().await,
        Err(RequestsError::UnsupportedKey(_))
    ));
    assert_eq!(Request::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn clears_a_sequential_pipeline_stage_by_stage(_app: Application) -> laravel::Result<()> {
    let (manager, finance) = (user("manager").await?, user("finance").await?);
    let request = make()
        .stages([
            StageDefinition::new([r(&manager)]).named("manager"),
            StageDefinition::new([r(&finance)]).named("finance"),
        ])
        .create()
        .await?;
    let api = requests().await?;

    assert!(latest_round(&request).await?.staged);
    assert!(api.approve(&request, &r(&finance), None).await.is_err());
    assert_eq!(api.approve(&request, &r(&manager), None).await?.status, Status::New);
    assert_eq!(
        request.current_stage().await?.and_then(|stage| stage.name).as_deref(),
        Some("finance")
    );
    assert_eq!(
        api.approve(&request, &r(&finance), None).await?.status,
        Status::Approved
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn rejects_the_whole_pipeline_when_a_stage_is_rejected(_app: Application) -> laravel::Result<()> {
    let (manager, finance) = (user("manager").await?, user("finance").await?);
    let request = make()
        .stages([
            StageDefinition::new([r(&manager)]).named("manager"),
            StageDefinition::new([r(&finance)]).named("finance"),
        ])
        .create()
        .await?;

    let rejected = requests().await?.reject(&request, &r(&manager), None).await?;

    assert_eq!(rejected.status, Status::Rejected);
    assert_eq!(latest_round(&request).await?.status, ApprovalStatus::Rejected);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn continues_past_a_rejected_stage_when_told_to(_app: Application) -> laravel::Result<()> {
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

    assert_eq!(api.reject(&request, &r(&manager), None).await?.status, Status::New);
    assert_eq!(
        request.current_stage().await?.and_then(|stage| stage.name).as_deref(),
        Some("finance")
    );
    assert_eq!(
        api.approve(&request, &r(&finance), None).await?.status,
        Status::Approved
    );
    Ok(())
}

#[laravel::test(app = with_workflows)]
async fn opens_a_flat_request_from_a_workflow_preset(_app: Application) -> laravel::Result<()> {
    let (a, b) = (user("a").await?, user("b").await?);
    let request = make()
        .workflow("payout")
        .require_approvals_from([r(&a), r(&b)])
        .create()
        .await?;

    let round = latest_round(&request).await?;
    assert_eq!(round.workflow.as_deref(), Some("payout"));
    assert_eq!(round.rule, ApprovalRule::Any);
    assert_eq!(
        requests().await?.approve(&request, &r(&b), None).await?.status,
        Status::Approved
    );
    Ok(())
}

#[laravel::test(app = with_workflows)]
async fn opens_a_staged_request_from_a_workflow_preset(_app: Application) -> laravel::Result<()> {
    let (a, b) = (user("a").await?, user("b").await?);
    let request = make()
        .workflow("release")
        .stage_approvers([vec![r(&a)], vec![r(&b)]])
        .create()
        .await?;
    let api = requests().await?;

    let round = latest_round(&request).await?;
    assert!(round.staged);
    assert_eq!(round.workflow.as_deref(), Some("release"));
    assert_eq!(api.approve(&request, &r(&a), None).await?.status, Status::New);
    assert_eq!(api.approve(&request, &r(&b), None).await?.status, Status::Approved);
    Ok(())
}

#[laravel::test(app = with_workflows)]
async fn gives_a_preset_round_the_request_deadline_or_its_own(app: Application) -> laravel::Result<()> {
    let start = common::at("2026-10-01T12:00:00Z");
    app.travel_to(start);
    let a = user("a").await?;
    let week = common::plus_minutes(start, 7 * 24 * 60);

    let dated = make()
        .workflow("timed")
        .require_approvals_from([r(&a)])
        .expires_at(week)
        .create()
        .await?;
    let undated = make()
        .workflow("timed")
        .require_approvals_from([r(&a)])
        .create()
        .await?;

    assert_eq!(latest_round(&dated).await?.expires_at, Some(week));
    assert_eq!(undated.expires_at, None);
    assert_eq!(
        latest_round(&undated).await?.expires_at,
        Some(common::plus_minutes(start, 60))
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_approvable_status_follows_the_round(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let request = make().require_approvals_from([r(&ada)]).create().await?;
    assert_eq!(request.current_approval_status().await?, ApprovalStatus::Pending);
    ada.approve(&request.model_ref(), None).await?;
    assert_eq!(request.current_approval_status().await?, ApprovalStatus::Approved);
    assert_eq!(common::fresh(&request).await?.status, Status::Approved);
    Ok(())
}
