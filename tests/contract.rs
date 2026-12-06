//! The PHP twin's contract fixtures: the requests table and a fixed scenario's status vocabulary,
//! stored rows, approval rounds, event sequence and error messages.

// Integer keys; `tests/string_keys.rs` covers the `uuid-*` / `ulid-*` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use std::sync::{LazyLock, Mutex};

use approvals_for_rust_laravel::{ApprovalRequest, ApprovalRule, StageDefinition};
use enums_for_rust_laravel::Helpers;
use laravel::event::Event;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::time::tz::TimeZone;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
use requests_for_rust_laravel::events::{
    ApprovalRecorded, ApprovalRevoked, RequestCancelled, RequestCreated, RequestExpired, RequestRejected,
    RequestStatusChanged,
};
use requests_for_rust_laravel::{Request, RequestsError, Status, make, requests};
use serde_json::{Value, json};

use common::r;

#[laravel::test(app = common::create)]
async fn the_schema_matches_the_php_twin(app: Application) -> laravel::Result<()> {
    let _ = &app;
    // The golden is the PHP twin's SQLite schema; the PostgreSQL leg checks behaviour only.
    if laravel::db::default_connection()?.driver() != laravel::db::Driver::Sqlite {
        return Ok(());
    }
    testing_for_rust_laravel::schema::assert_matches_golden(common::DIR, "contract/schema.sqlite.json", &["requests"])
        .await
}

/// The events the scenario dispatched, in order, with raw ids (made relative at the end).
static EVENTS: LazyLock<Mutex<Vec<Value>>> = LazyLock::new(Mutex::default);

fn record(event: Value) {
    if let Ok(mut events) = EVENTS.lock() {
        events.push(event);
    }
}

fn actor(reference: &ModelRef) -> Value {
    json!({ "type": reference.kind, "id": reference.id })
}

fn create_scenario() -> Application {
    common::configure()
        .with_events(|events, _| {
            events.listen_at_dispatch(async |event: Event<RequestCreated>| {
                record(json!({ "event": "RequestCreated", "request": event.request.id }));
            });
            events.listen_at_dispatch(async |event: Event<RequestStatusChanged>| {
                record(json!({
                    "event": "RequestStatusChanged",
                    "request": event.request.id,
                    "status": event.request.status.as_str(),
                }));
            });
            events.listen_at_dispatch(async |event: Event<RequestRejected>| {
                record(
                    json!({ "event": "RequestRejected", "request": event.request.id, "actor": actor(&event.actor) }),
                );
            });
            events.listen_at_dispatch(async |event: Event<RequestCancelled>| {
                record(json!({ "event": "RequestCancelled", "request": event.request.id }));
            });
            events.listen_at_dispatch(async |event: Event<RequestExpired>| {
                record(json!({ "event": "RequestExpired", "request": event.request.id }));
            });
            events.listen_at_dispatch(async |event: Event<ApprovalRecorded>| {
                record(
                    json!({ "event": "ApprovalRecorded", "request": event.request.id, "actor": actor(&event.actor) }),
                );
            });
            events.listen_at_dispatch(async |event: Event<ApprovalRevoked>| {
                record(
                    json!({ "event": "ApprovalRevoked", "request": event.request.id, "actor": actor(&event.actor) }),
                );
            });
        })
        .create()
}

fn datetime(instant: Option<Timestamp>) -> Value {
    instant.map_or(Value::Null, |instant| {
        Value::from(
            instant
                .to_zoned_datetime(TimeZone::UTC)
                .strftime("%Y-%m-%d %H:%M:%S")
                .to_string(),
        )
    })
}

fn message(result: Result<Request, RequestsError>) -> String {
    match result {
        Ok(_) => panic!("expected the call to fail"),
        Err(error) => error.to_string(),
    }
}

/// Ids relative to the scenario's first user and request, as the PHP fixture writes them.
struct Bases {
    user: i64,
    request: i64,
}

impl Bases {
    fn user(&self, id: &Value) -> Value {
        id.as_i64().map_or(Value::Null, |id| Value::from(id - self.user + 1))
    }

    fn reference(&self, kind: Option<&str>, id: Option<i64>) -> Value {
        match (kind, id) {
            (Some(kind), Some(id)) => json!({ "type": kind, "id": id - self.user + 1 }),
            _ => Value::Null,
        }
    }

    fn event(&self, mut event: Value) -> Value {
        if let Some(request) = event.get("request").and_then(Value::as_i64) {
            event["request"] = Value::from(request - self.request + 1);
        }
        if let Some(id) = event.pointer("/actor/id").cloned() {
            event["actor"]["id"] = self.user(&id);
        }
        event
    }
}

// One scenario, in the PHP fixture's order: splitting it would scatter the steps the golden pins.
#[allow(clippy::too_many_lines)]
#[laravel::test(app = create_scenario)]
async fn the_scenario_matches_the_php_twin(app: Application) -> laravel::Result<()> {
    if !common::on_sqlite() {
        // Ids, JSON key order and timestamps are SQLite's in the golden.
        return Ok(());
    }
    if let Ok(mut events) = EVENTS.lock() {
        events.clear();
    }
    let start = common::at("2026-10-01T12:00:00Z");
    app.travel_to(start);

    let ada = common::user("ada").await?;
    let bob = common::user("bob").await?;
    let cyd = common::user("cyd").await?;
    let dan = common::user("dan").await?;
    let api = requests().await?;

    // A flat, unanimous round with a repeated approver: approved, reopened, then rejected.
    let r1 = make()
        .author(r(&ada))
        .kind("leave")
        .title("Holiday")
        .description("Two weeks.")
        .meta(json!({ "days": 10, "paid": true }))
        .require_approvals_from([r(&bob), r(&cyd), r(&bob)])
        .create()
        .await?;
    let r1 = api.approve(&r1, &r(&bob), Some("Fine.".to_owned())).await?;
    let r1 = api.approve(&r1, &r(&cyd), None).await?;
    let r1 = api.reopen(&r1, &r(&bob), None).await?;
    let r1 = api.reject(&r1, &r(&cyd), Some("No.".to_owned())).await?;

    // No approvers: every decision resolves it at once.
    let r2 = make().author(r(&bob)).create().await?;
    let r2 = api.approve(&r2, &r(&ada), None).await?;
    let r2 = api.reject(&r2, &r(&cyd), None).await?;
    let r2 = api.cancel(&r2).await?;
    let already_resolved = message(api.approve(&r2, &r(&ada), None).await);

    // A quorum round with a deadline: expired, refused, reopened.
    let r3 = make()
        .require_approvals_from([r(&ada), r(&bob), r(&cyd)])
        .rule(ApprovalRule::Quorum)
        .quorum(2)
        .expires_at(common::plus_minutes(start, 24 * 60))
        .create()
        .await?;
    let r3 = api.approve(&r3, &r(&ada), None).await?;
    let r3 = api.expire(&r3).await?;
    let expired = message(api.reject(&r3, &r(&bob), None).await);
    let r3 = api.reopen(&r3, &r(&ada), None).await?;

    // A staged pipeline, rejected in its second stage.
    let r4 = make()
        .stages([
            StageDefinition::new([r(&ada)]).named("manager"),
            StageDefinition::new([r(&bob)]).any().named("finance"),
        ])
        .create()
        .await?;
    let r4 = api.approve(&r4, &r(&ada), None).await?;
    let r4 = api.reject(&r4, &r(&bob), Some("Over budget.".to_owned())).await?;
    // The enforced graph is pinned in tests/lifecycle.rs; settings are fixed per application, so
    // the message comes from the error itself.
    let invalid_transition = RequestsError::InvalidStatusTransition {
        from: r4.status,
        to: Status::Approved,
    }
    .to_string();

    // A declared approver gone before the reopen.
    let r5 = make().require_approvals_from([r(&dan)]).create().await?;
    let r5 = api.approve(&r5, &r(&dan), None).await?;
    let dan_id = dan.id;
    dan.delete().await?;
    let approver_missing = message(api.reopen(&r5, &r(&ada), None).await);

    let mixed = message(
        make()
            .require_approvals_from([r(&ada)])
            .stages([StageDefinition::new([r(&bob)]).named("manager")])
            .create()
            .await,
    );

    // Past due: the sweep expires it.
    let r6 = make()
        .author(r(&cyd))
        .expires_at(common::plus_minutes(start, -1))
        .create()
        .await?;
    let dry_run = api.expire_due(true, 500).await?;
    let swept = api.expire_due(false, 500).await?;

    let bases = Bases {
        user: ada.id,
        request: r1.id,
    };
    let relative = |text: String| {
        let mut text = text;
        for request in [&r1, &r2, &r3, &r4, &r5, &r6] {
            text = text.replace(
                &format!("#{}", request.id),
                &format!("#{}", request.id - bases.request + 1),
            );
        }
        text.replace(
            &format!("user #{dan_id}"),
            &format!("user #{}", dan_id - bases.user + 1),
        )
    };

    let mut rows = Vec::new();
    for request in Request::query().order_by(Request::id.asc()).get().await? {
        let mut rounds = Vec::new();
        for round in ApprovalRequest::query()
            .filter(ApprovalRequest::of(&request.model_ref()))
            .filter(ApprovalRequest::kept())
            .order_by(ApprovalRequest::id.asc())
            .get()
            .await?
        {
            let stages: Vec<Value> = round
                .stages()
                .await
                .map_err(laravel::Error::from)?
                .iter()
                .map(
                    |stage| json!({ "name": stage.name, "rule": stage.rule.as_str(), "status": stage.status.as_str() }),
                )
                .collect();
            let approvers: Vec<Value> = round
                .named_approvers()
                .iter()
                .map(|approver| {
                    let id = match approver.id {
                        RefKey::Int(id) => Some(id),
                        RefKey::String(_) => None,
                    };
                    bases.reference(Some(&approver.kind), id)
                })
                .collect();
            rounds.push(json!({
                "subject_type": round.subject_type,
                "rule": round.rule.as_str(),
                "quorum": round.quorum,
                "required_approvers": round.required_approvers,
                "staged": round.staged,
                "reject_on_stage_rejection": round.reject_on_stage_rejection,
                "workflow": round.workflow,
                "status": round.status.as_str(),
                "expires_at": datetime(round.expires_at),
                "approvers": approvers,
                "stages": stages,
            }));
        }
        rows.push(json!({
            "id": request.id - bases.request + 1,
            "status": request.status.as_str(),
            "author": bases.reference(request.author_type.as_deref(), request.author_id),
            "type": request.r#type,
            "title": request.title,
            "description": request.description,
            "meta": request.meta,
            "require_approvals_from": request.require_approvals_from.as_ref().map(|ids| {
                ids.as_array().map_or_else(Vec::new, |ids| ids.iter().map(|id| bases.user(id)).collect::<Vec<_>>())
            }),
            "expires_at": datetime(request.expires_at),
            "rounds": rounds,
        }));
    }

    let mut statuses = serde_json::Map::new();
    for status in Status::ALL {
        statuses.insert(
            status.as_str().to_owned(),
            json!({
                "label": status.label(),
                "terminal": status.is_terminal(),
                "open": status.is_open(),
                "transitions": status.allowed_transitions().iter().map(|to| to.as_str()).collect::<Vec<_>>(),
            }),
        );
    }

    let events: Vec<Value> = EVENTS
        .lock()
        .map_or_default(|events| events.iter().cloned().map(|event| bases.event(event)).collect());

    let fixture = json!({
        "statuses": statuses,
        "rows": rows,
        "events": events,
        "sweep": { "dry_run": dry_run, "expired": swept },
        "errors": {
            "request_already_resolved": relative(already_resolved),
            "request_already_resolved_expired": relative(expired),
            "invalid_status_transition": relative(invalid_transition),
            "approver_missing": relative(approver_missing),
            "mixed_approvers": relative(mixed),
        },
    });
    testing_for_rust_laravel::goldens::assert_json_matches(common::DIR, "contract/wire.json", &fixture);
    Ok(())
}
