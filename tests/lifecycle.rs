//! Deciding, cancelling and expiring requests: the status writer, the closed-request rule and the
//! enforced graph (the PHP `ResolveRequestTest`, `ClosedRequestTest`, `CancelRequestTest`,
//! `ExpireRequestTest`, `TransitionGuardTest`, `StatusLockTest`).

// Integer keys; `tests/string_keys.rs` covers the `uuid-*` / `ulid-*` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use approvals_for_rust_laravel::{Approval, ApprovalStatus, GivesApprovals};
use laravel::event;
use laravel::model::update;
use laravel::testing::prelude::*;
use requests_for_rust_laravel::actions::ResolveRequest;
use requests_for_rust_laravel::events::{
    ApprovalRecorded, ApprovalRevoked, RequestCancelled, RequestExpired, RequestRejected, RequestStatusChanged,
};
use requests_for_rust_laravel::{NewRequest, RequestsError, Status, make, requests};

use common::{fresh, r, user};

fn enforcing() -> Application {
    common::create_with(&[("REQUESTS_ENFORCE_TRANSITIONS", "true")])
}

#[laravel::test(app = common::create)]
async fn approves_at_once_without_approvers(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let request = make().create().await?;
    let events = event::fake().only::<RequestStatusChanged>();

    let approved = requests().await?.approve(&request, &r(&ada), None).await?;

    assert_eq!(approved.status, Status::Approved);
    assert_eq!(fresh(&request).await?.status, Status::Approved);
    events.assert_dispatched_where::<RequestStatusChanged>(|changed| {
        changed.request.id == request.id && changed.request.status == Status::Approved
    });
    Ok(())
}

#[laravel::test(app = common::create)]
async fn holds_at_new_until_every_approver_approved(_app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    let request = make().require_approvals_from([r(&ada), r(&bob)]).create().await?;
    let events = event::fake().only::<RequestStatusChanged>();
    let api = requests().await?;

    let held = api.approve(&request, &r(&ada), None).await?;
    assert_eq!(held.status, Status::New);
    events.assert_not_dispatched::<RequestStatusChanged>();
    assert!(ada.has_approved(&request.model_ref()).await?);
    assert!(!bob.has_approved(&request.model_ref()).await?);

    let approved = api.approve(&request, &r(&bob), None).await?;
    assert_eq!(approved.status, Status::Approved);
    events.assert_dispatched_times::<RequestStatusChanged>(1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_unanimous_round_rejects_on_the_first_rejection(_app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    let request = make().require_approvals_from([r(&ada), r(&bob)]).create().await?;
    let events = event::fake().only::<RequestRejected>();

    let rejected = requests()
        .await?
        .reject(&request, &r(&ada), Some("Out of policy".to_owned()))
        .await?;

    assert_eq!(rejected.status, Status::Rejected);
    assert!(ada.has_rejected(&request.model_ref()).await?);
    let decision = Approval::query()
        .filter(Approval::status.eq(ApprovalStatus::Rejected))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("no rejection"))?;
    assert_eq!(decision.reason.as_deref(), Some("Out of policy"));
    events.assert_dispatched_where::<RequestRejected>(|event| event.request.id == request.id && event.actor == r(&ada));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn fires_the_decision_events_with_the_actor(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let request = make().create().await?;
    let events = event::fake()
        .only::<ApprovalRecorded>()
        .only::<ApprovalRevoked>()
        .only::<RequestRejected>();
    let api = requests().await?;

    api.approve(&request, &r(&ada), Some("Looks good".to_owned())).await?;
    events
        .assert_dispatched_where::<ApprovalRecorded>(|event| event.request.id == request.id && event.actor == r(&ada));
    let approval = Approval::query()
        .filter(Approval::status.eq(ApprovalStatus::Approved))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("no approval"))?;
    assert_eq!(approval.reason.as_deref(), Some("Looks good"));

    api.reject(&request, &r(&ada), None).await?;
    events.assert_dispatched_where::<RequestRejected>(|event| event.actor == r(&ada));

    api.reopen(&request, &r(&ada), None).await?;
    events.assert_dispatched_where::<ApprovalRevoked>(|event| event.actor == r(&ada));
    assert_eq!(fresh(&request).await?.status, Status::New);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn writes_a_lone_rejection_before_announcing_it(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let request = make().create().await?;
    let events = event::fake().only::<RequestRejected>();

    requests().await?.reject(&request, &r(&ada), None).await?;

    events.assert_dispatched_where::<RequestRejected>(|event| event.request.status == Status::Rejected);
    assert_eq!(fresh(&request).await?.status, Status::Rejected);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_raw_action_reopens_and_revokes_an_approval(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let request = requests()
        .await?
        .create(NewRequest::new().status(Status::Approved))
        .await?;
    ada.approve(&request.model_ref(), None).await?;

    let reopened = ResolveRequest::new()
        .execute(&request, &r(&ada), Status::New, None)
        .await?;

    assert_eq!(reopened.status, Status::New);
    assert!(!ada.has_approved(&request.model_ref()).await?);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn routes_a_raw_cancel_or_expiry_through_the_lifecycle_actions(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let cancelled = make().require_approvals_from([r(&ada)]).create().await?;
    let expired = make().require_approvals_from([r(&ada)]).create().await?;
    let events = event::fake().only::<RequestCancelled>().only::<RequestExpired>();
    let action = ResolveRequest::new();

    action.execute(&cancelled, &r(&ada), Status::Cancelled, None).await?;
    action.execute(&expired, &r(&ada), Status::Expired, None).await?;

    events.assert_dispatched_where::<RequestCancelled>(|event| event.request.id == cancelled.id);
    events.assert_dispatched_where::<RequestExpired>(|event| event.request.id == expired.id);
    assert_eq!(
        common::latest_round(&cancelled).await?.status,
        ApprovalStatus::Cancelled
    );
    assert_eq!(common::latest_round(&expired).await?.status, ApprovalStatus::Expired);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn refuses_a_decision_on_a_copy_loaded_before_a_cancel(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let request = make().create().await?;
    let stale = request.clone();
    let api = requests().await?;
    api.cancel(&request).await?;

    let refused = api.approve(&stale, &r(&ada), None).await;

    assert!(matches!(
        refused,
        Err(RequestsError::AlreadyResolved {
            status: Status::Cancelled
        })
    ));
    assert_eq!(fresh(&request).await?.status, Status::Cancelled);
    assert!(!ada.has_approved(&request.model_ref()).await?);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn refuses_to_reopen_a_copy_loaded_before_a_cancel(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let request = make().require_approvals_from([r(&ada)]).create().await?;
    let api = requests().await?;
    let stale = api.approve(&request, &r(&ada), None).await?;
    api.cancel(&request).await?;

    let refused = api.reopen(&stale, &r(&ada), None).await;

    assert!(matches!(refused, Err(RequestsError::AlreadyResolved { .. })));
    assert_eq!(fresh(&request).await?.status, Status::Cancelled);
    assert_eq!(common::round_count(&request).await?, 1);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn expires_an_overdue_request_instead_of_deciding_it(app: Application) -> laravel::Result<()> {
    let start = common::at("2026-10-01T12:00:00Z");
    app.travel_to(start);
    let ada = user("ada").await?;
    let lone = make()
        .expires_at(common::plus_minutes(start, 7 * 24 * 60))
        .create()
        .await?;
    let rounded = make()
        .require_approvals_from([r(&ada)])
        .expires_at(common::plus_minutes(start, 7 * 24 * 60))
        .create()
        .await?;
    app.travel_to(common::plus_minutes(start, 8 * 24 * 60));
    let events = event::fake().only::<RequestExpired>();
    let api = requests().await?;

    for request in [&lone, &rounded] {
        assert!(matches!(
            api.approve(request, &r(&ada), None).await,
            Err(RequestsError::AlreadyResolved {
                status: Status::Expired
            })
        ));
        assert!(matches!(
            api.reject(request, &r(&ada), None).await,
            Err(RequestsError::AlreadyResolved {
                status: Status::Expired
            })
        ));
        assert_eq!(fresh(request).await?.status, Status::Expired);
        assert!(!ada.has_approved(&request.model_ref()).await?);
        assert!(!ada.has_rejected(&request.model_ref()).await?);
    }
    events.assert_dispatched_times::<RequestExpired>(2);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_closed_request_refuses_decisions(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let api = requests().await?;
    let cancelled = api.cancel(&make().create().await?).await?;
    let expired = api.expire(&make().create().await?).await?;

    for (request, status) in [(&cancelled, Status::Cancelled), (&expired, Status::Expired)] {
        assert!(matches!(
            api.approve(request, &r(&ada), None).await,
            Err(RequestsError::AlreadyResolved { status: held }) if held == status
        ));
        assert!(matches!(
            api.reject(request, &r(&ada), None).await,
            Err(RequestsError::AlreadyResolved { .. })
        ));
    }
    // A cancelled request is final; an expired one can't be cancelled.
    assert!(matches!(
        api.reopen(&cancelled, &r(&ada), None).await,
        Err(RequestsError::AlreadyResolved { .. })
    ));
    assert!(matches!(
        api.cancel(&expired).await,
        Err(RequestsError::AlreadyResolved {
            status: Status::Expired
        })
    ));
    assert!(matches!(
        api.expire(&cancelled).await,
        Err(RequestsError::AlreadyResolved {
            status: Status::Cancelled
        })
    ));
    Ok(())
}

#[laravel::test(app = enforcing)]
async fn the_closed_rule_wins_over_the_enforced_graph(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let api = requests().await?;
    let cancelled = api.cancel(&make().create().await?).await?;

    assert!(matches!(
        api.approve(&cancelled, &r(&ada), None).await,
        Err(RequestsError::AlreadyResolved { .. })
    ));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn cancelling_twice_and_expiring_twice_are_no_ops(_app: Application) -> laravel::Result<()> {
    let api = requests().await?;
    let cancelled = make().create().await?;
    let expired = make().create().await?;
    api.cancel(&cancelled).await?;
    api.expire(&expired).await?;
    let events = event::fake()
        .only::<RequestStatusChanged>()
        .only::<RequestCancelled>()
        .only::<RequestExpired>();

    assert_eq!(api.cancel(&cancelled).await?.status, Status::Cancelled);
    assert_eq!(api.expire(&expired).await?.status, Status::Expired);

    events.assert_not_dispatched::<RequestStatusChanged>();
    events.assert_not_dispatched::<RequestCancelled>();
    events.assert_not_dispatched::<RequestExpired>();
    Ok(())
}

#[laravel::test(app = common::create)]
async fn refuses_a_decision_once_the_round_is_over_until_reopened(_app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    let request = make().require_approvals_from([r(&ada), r(&bob)]).create().await?;
    let api = requests().await?;
    api.reject(&request, &r(&ada), None).await?;

    let refused = api.approve(&request, &r(&bob), None).await;
    assert!(matches!(refused, Err(RequestsError::AlreadyResolved { .. })));

    api.reopen(&request, &r(&ada), None).await?;
    api.approve(&request, &r(&ada), None).await?;
    let approved = api.approve(&request, &r(&bob), None).await?;
    assert_eq!(approved.status, Status::Approved);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_engine_never_moves_a_closed_request(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let request = make().require_approvals_from([r(&ada)]).create().await?;
    // Cancelled behind the round's back: the round stays open, then resolves late.
    let mut stored = fresh(&request).await?;
    update!(stored {
        status: Status::Cancelled
    })
    .await?;

    ada.approve(&request.model_ref(), None).await?;

    assert_eq!(fresh(&request).await?.status, Status::Cancelled);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn cancelling_closes_the_round_so_a_late_approval_cannot_revive_it(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let api = requests().await?;
    for expire in [false, true] {
        let request = make().require_approvals_from([r(&ada)]).create().await?;
        let closed = if expire {
            api.expire(&request).await?
        } else {
            api.cancel(&request).await?
        };
        assert!(ada.approve(&request.model_ref(), None).await.is_err());
        assert_eq!(fresh(&request).await?.status, closed.status);
        let outcome = if expire {
            ApprovalStatus::Expired
        } else {
            ApprovalStatus::Cancelled
        };
        assert_eq!(common::latest_round(&request).await?.status, outcome);
    }
    Ok(())
}

#[laravel::test(app = common::create)]
async fn leaves_a_resolved_round_alone_when_the_request_is_cancelled(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let api = requests().await?;
    let request = make().require_approvals_from([r(&ada)]).create().await?;
    api.approve(&request, &r(&ada), None).await?;

    let cancelled = api.cancel(&request).await?;

    assert_eq!(cancelled.status, Status::Cancelled);
    assert_eq!(common::latest_round(&request).await?.status, ApprovalStatus::Approved);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn retires_the_outstanding_asks_of_the_round_it_closes(_app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("ada").await?, user("bob").await?);
    let api = requests().await?;
    for (expire, outcome) in [(false, ApprovalStatus::Cancelled), (true, ApprovalStatus::Expired)] {
        let request = make().require_approvals_from([r(&ada), r(&bob)]).create().await?;
        let ask = approvals_for_rust_laravel::approvals()
            .await?
            .ask(approvals_for_rust_laravel::Ask::new(request.model_ref(), r(&ada)))
            .await?;
        if expire {
            api.expire(&request).await?;
        } else {
            api.cancel(&request).await?;
        }
        let ask = Approval::query()
            .find(ask.id)
            .await?
            .ok_or_else(|| laravel::Error::msg("ask gone"))?;
        assert_eq!(ask.status, ApprovalStatus::Cancelled);
        assert_eq!(common::latest_round(&request).await?.status, outcome);
    }
    Ok(())
}

#[laravel::test(app = common::create)]
async fn cancels_an_overdue_request_whose_round_closes_as_expired(app: Application) -> laravel::Result<()> {
    let start = common::at("2026-10-01T12:00:00Z");
    app.travel_to(start);
    let ada = user("ada").await?;
    let request = make()
        .require_approvals_from([r(&ada)])
        .expires_at(common::plus_minutes(start, 24 * 60))
        .create()
        .await?;
    app.travel_to(common::plus_minutes(start, 2 * 24 * 60));
    let events = event::fake().only::<RequestCancelled>().only::<RequestExpired>();

    let cancelled = requests().await?.cancel(&request).await?;

    assert_eq!(cancelled.status, Status::Cancelled);
    assert_eq!(common::latest_round(&request).await?.status, ApprovalStatus::Expired);
    events.assert_dispatched_times::<RequestCancelled>(1);
    events.assert_not_dispatched::<RequestExpired>();
    Ok(())
}

#[laravel::test(app = common::create)]
async fn checks_the_stored_status_before_cancelling_or_expiring(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let api = requests().await?;
    let request = make().create().await?;
    let stale = request.clone();
    api.approve(&request, &r(&ada), None).await?;
    api.cancel(&request).await?;

    assert!(matches!(
        api.expire(&stale).await,
        Err(RequestsError::AlreadyResolved {
            status: Status::Cancelled
        })
    ));
    let other = make().create().await?;
    let stale = other.clone();
    api.expire(&other).await?;
    let again = api.expire(&stale).await?;
    assert_eq!(again.status, Status::Expired);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn refuses_to_move_a_request_whose_row_is_gone(_app: Application) -> laravel::Result<()> {
    let request = make().create().await?;
    request.clone().force_delete().await.map_err(laravel::Error::from)?;

    assert!(matches!(
        requests().await?.expire(&request).await,
        Err(RequestsError::MissingRequest(id)) if id == request.id
    ));
    Ok(())
}

#[laravel::test(app = enforcing)]
async fn the_enforced_graph_refuses_illegal_moves(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let api = requests().await?;
    let rejected = api.reject(&make().create().await?, &r(&ada), None).await?;

    assert!(matches!(
        api.approve(&rejected, &r(&ada), None).await,
        Err(RequestsError::InvalidStatusTransition {
            from: Status::Rejected,
            to: Status::Approved
        })
    ));
    let approved = api.approve(&make().create().await?, &r(&ada), None).await?;
    assert!(matches!(
        api.expire(&approved).await,
        Err(RequestsError::InvalidStatusTransition { .. })
    ));
    // Legal moves pass.
    assert_eq!(api.reopen(&rejected, &r(&ada), None).await?.status, Status::New);
    assert_eq!(api.expire(&make().create().await?).await?.status, Status::Expired);
    assert_eq!(
        api.cancel(&approved).await?.status,
        Status::Cancelled,
        "approved → cancelled is in the graph"
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_graph_is_not_enforced_by_default(_app: Application) -> laravel::Result<()> {
    let ada = user("ada").await?;
    let api = requests().await?;
    let rejected = api.reject(&make().create().await?, &r(&ada), None).await?;

    assert_eq!(api.approve(&rejected, &r(&ada), None).await?.status, Status::Approved);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn answers_whether_a_move_is_allowed(_app: Application) -> laravel::Result<()> {
    let api = requests().await?;
    let request = make().create().await?;
    assert!(api.can_transition(&request, Status::Approved));
    assert!(api.can_transition(&request, Status::New));
    let cancelled = api.cancel(&request).await?;
    assert!(!api.can_transition(&cancelled, Status::New));
    assert!(api.can_transition(&cancelled, Status::Cancelled));
    Ok(())
}

// The messages need the application's translator; the test macro takes async functions only.
#[allow(clippy::unused_async)]
#[laravel::test(app = common::create)]
async fn the_error_messages_are_translated(_app: Application) -> laravel::Result<()> {
    let error = RequestsError::AlreadyResolved {
        status: Status::Cancelled,
    };
    assert_eq!(
        error.to_string(),
        "The request is already resolved (Cancelled) and cannot be changed."
    );
    package_toolkit_for_rust_laravel::locale::set("sk");
    assert_eq!(
        error.to_string(),
        "Žiadosť je už uzavretá (Cancelled) a nie je možné ju zmeniť."
    );
    let transition = RequestsError::InvalidStatusTransition {
        from: Status::New,
        to: Status::Expired,
    };
    assert_eq!(
        transition.to_string(),
        "Stav žiadosti nie je možné zmeniť z „New“ na „Expired“."
    );
    Ok(())
}
