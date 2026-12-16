//! Authors keyed by UUID or ULID (`REQUESTS_KEY_TYPE`, the `uuid-keys` / `ulid-keys` features) and
//! requests keyed by UUID or ULID (`REQUESTS_PRIMARY_KEY_TYPE`, the `uuid-ids` / `ulid-ids`
//! features, which key approvals' approvers too):
//! `cargo test --features sqlite,uuid-keys,uuid-ids --test string_keys`. The PHP twin's
//! `UuidKeyTest` / `UlidKeyTest`.

#![cfg(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
))]

use approvals_for_rust_laravel::{ApprovalStatus, ApprovalsServiceProvider, GivesApprovals, SoftDeletable};
use laravel::model::{create, model};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use requests_for_rust_laravel::{
    ApproverKey, HasRequests, HostKey, ModelRef, RefKey, Request, RequestsApi, RequestsError, RequestsFake,
    RequestsServiceProvider, Status, host_key_type, make, parse_request_id, primary_key_type, requests,
};

laravel::db::migrations!(fn string_migrations = "tests/string_migrations");

/// An author, keyed by `REQUESTS_KEY_TYPE`.
#[model(table = "members", morph = "member")]
pub struct Member {
    /// The key.
    pub id: HostKey,
    /// The name.
    #[default]
    pub name: String,
    /// When it was created.
    pub created_at: Option<Timestamp>,
    /// When it last changed.
    pub updated_at: Option<Timestamp>,
}

impl HasRequests for Member {}

/// An approver, keyed by approvals' host key type.
#[model(table = "reviewers", morph = "reviewer")]
pub struct Reviewer {
    /// The key.
    pub id: ApproverKey,
    /// The name.
    #[default]
    pub name: String,
    /// When it was created.
    pub created_at: Option<Timestamp>,
    /// When it last changed.
    pub updated_at: Option<Timestamp>,
    /// When it was trashed.
    pub deleted_at: Option<Timestamp>,
}

impl SoftDeletable for Reviewer {
    const DELETED_AT: Option<&'static str> = Some("deleted_at");
}

impl GivesApprovals for Reviewer {}

fn configure(key_type: &str, primary_key_type: &str) -> laravel::foundation::ApplicationBuilder {
    let connection = std::env::var("DB_CONNECTION").unwrap_or_else(|_| "sqlite".to_owned());
    let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite::memory:".to_owned());
    testing_for_rust_laravel::app::configure(
        env!("CARGO_MANIFEST_DIR"),
        ApprovalsServiceProvider::new().approver::<Reviewer>(),
    )
    .with_providers(|providers| {
        providers.add(RequestsServiceProvider::new().approver::<Reviewer>());
    })
    .with_envs([
        ("DB_CONNECTION".to_owned(), connection),
        ("DATABASE_URL".to_owned(), url),
        ("REQUESTS_KEY_TYPE".to_owned(), key_type.to_owned()),
        ("REQUESTS_PRIMARY_KEY_TYPE".to_owned(), primary_key_type.to_owned()),
        (
            "APPROVALS_KEY_TYPE".to_owned(),
            requests_for_rust_laravel::primary_key_type().to_owned(),
        ),
    ])
    .with_migrations(string_migrations())
    .refresh_database()
}

fn keyed() -> Application {
    configure(host_key_type(), primary_key_type()).create()
}

async fn member(name: &str) -> laravel::Result<Member> {
    create!(Member { name: name }).await
}

async fn reviewer(name: &str) -> laravel::Result<Reviewer> {
    create!(Reviewer { name: name }).await
}

/// `id` in the other case: a lower-case ULID (what PHP's `HasUlids` stores) or an upper-case UUID.
fn other_case(id: &RefKey) -> String {
    let id = id.to_string();
    if id.len() == 26 {
        id.to_lowercase()
    } else {
        id.to_uppercase()
    }
}

#[laravel::test(app = keyed)]
async fn a_string_keyed_request_is_decided_through_its_round(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let author = member("ada").await?;
    let (alice, bob) = (reviewer("alice").await?, reviewer("bob").await?);
    let request = make()
        .author(ModelRef::of(&author))
        .require_approvals_from([ModelRef::of(&alice), ModelRef::of(&bob), ModelRef::of(&alice)])
        .create()
        .await?;

    assert_eq!(request.author(), Some(ModelRef::of(&author)));
    assert_eq!(request.required_approver_ids(), vec![alice.id, bob.id]);
    assert_eq!(parse_request_id(&request.model_ref().id), Some(request.id));
    let round = approvals_for_rust_laravel::ApprovalRequest::query()
        .filter(approvals_for_rust_laravel::ApprovalRequest::of(&request.model_ref()))
        .first()
        .await?
        .unwrap_or_else(|| panic!("a round"));
    assert_eq!(round.subject_id, Some(request.id));

    let api = requests().await?;
    api.approve(&request, &ModelRef::of(&alice), None).await?;
    let decided = api.approve(&request, &ModelRef::of(&bob), None).await?;
    assert_eq!(decided.status, Status::Approved);
    let stored = Request::query()
        .find(request.id)
        .await?
        .unwrap_or_else(|| panic!("stored"));
    assert_eq!(stored.status, Status::Approved);
    let authored: Vec<_> = author.authored_requests().await?.into_iter().map(|r| r.id).collect();
    assert_eq!(authored, vec![request.id]);
    assert_eq!(
        api.authored_by(&ModelRef::of(&author), Some(Status::Approved))
            .await?
            .len(),
        1
    );
    Ok(())
}

#[laravel::test(app = keyed)]
async fn string_keyed_requests_reopen_cancel_and_expire(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let alice = reviewer("alice").await?;
    let api = requests().await?;
    let request = make().require_approvals_from([ModelRef::of(&alice)]).create().await?;
    api.reject(&request, &ModelRef::of(&alice), None).await?;
    let reopened = api.reopen(&request, &ModelRef::of(&alice), None).await?;
    assert_eq!(reopened.status, Status::New);
    let cancelled = api.cancel(&reopened).await?;
    assert_eq!(cancelled.status, Status::Cancelled);
    let round = approvals_for_rust_laravel::ApprovalRequest::query()
        .filter(approvals_for_rust_laravel::ApprovalRequest::of(&request.model_ref()))
        .order_by(approvals_for_rust_laravel::ApprovalRequest::id.desc())
        .first()
        .await?
        .unwrap_or_else(|| panic!("a round"));
    assert_eq!(round.status, ApprovalStatus::Cancelled);

    for _ in 0..3 {
        Request::factory().expired().create().await?;
    }
    assert_eq!(api.expire_due(false, 1).await?, 3);
    assert_eq!(
        Request::query()
            .filter(Request::with_status(Status::Expired))
            .count()
            .await?,
        3
    );

    // A request without approvers is decided by anyone.
    let open = make().create().await?;
    assert_eq!(
        api.approve(&open, &ModelRef::of(&alice), None).await?.status,
        Status::Approved
    );
    Ok(())
}

#[laravel::test(app = keyed)]
async fn keys_the_build_does_not_store_are_refused(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let author = member("ada").await?;
    let alice = reviewer("alice").await?;

    // An author key of another type, or another spelling of a UUID, is refused before anything is
    // written; a lower-case ULID is the same author (PHP's `HasUlids` stores that spelling).
    let wrong_author = if host_key_type() == "bigint" {
        ModelRef::new("member", "0193b6a2-6f1e-7c3a-9d2b-4c5e6f708192")
    } else {
        ModelRef::new("member", 5_i64)
    };
    let refused = make().author(wrong_author).create().await;
    assert!(matches!(refused, Err(RequestsError::UnsupportedKey(_))), "{refused:?}");
    let respelled = ModelRef::new("member", other_case(&ModelRef::of(&author).id));
    let made = make().author(respelled.clone()).create().await;
    if host_key_type() == "ulid" {
        assert_eq!(made?.author(), Some(ModelRef::of(&author)));
        assert_eq!(
            Request::query()
                .filter(Request::authored_by(&respelled))
                .count()
                .await?,
            1
        );
    } else if host_key_type() == "uuid" {
        assert!(matches!(made, Err(RequestsError::UnsupportedKey(_))), "{made:?}");
        assert_eq!(
            Request::query()
                .filter(Request::authored_by(&respelled))
                .count()
                .await?,
            0
        );
    }

    // So is an approver key approvals doesn't store.
    let wrong_approver = if primary_key_type() == "bigint" {
        ModelRef::new("reviewer", "01HZY3M5Q8V2N4K6R9T0W1X2Y3")
    } else {
        ModelRef::new("reviewer", 5_i64)
    };
    let refused = make()
        .require_approvals_from([ModelRef::of(&alice), wrong_approver])
        .create()
        .await;
    assert!(matches!(refused, Err(RequestsError::UnsupportedKey(_))), "{refused:?}");
    let message = refused.err().map_or_default(|error| error.to_string());
    assert!(message.starts_with("Only "), "{message}");
    assert_eq!(
        Request::query().filter(Request::kept()).count().await?,
        u64::from(host_key_type() != "uuid")
    );
    Ok(())
}

#[laravel::test(app = keyed)]
async fn the_fake_mints_keys_of_the_builds_type(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let fake = RequestsFake::new();
    let first = fake.create(make().into_input()).await?;
    let second = fake.create(make().into_input()).await?;
    assert_ne!(first.id, second.id);
    assert_eq!(parse_request_id(&first.model_ref().id), Some(first.id));
    fake.assert_created(Some(2));
    Ok(())
}

#[laravel::test]
async fn a_key_type_other_than_the_build_stores_stops_the_boot() {
    let other = |stored: &str| if stored == "bigint" { "uuid" } else { "bigint" };
    for (key_type, primary, named) in [
        (other(host_key_type()), primary_key_type(), "requests.key_type"),
        (host_key_type(), other(primary_key_type()), "requests.primary_key_type"),
    ] {
        let error = configure(key_type, primary)
            .create()
            .boot()
            .await
            .err()
            .map_or_default(|error| error.to_string());
        assert!(error.contains(named), "{key_type}/{primary}: {error}");
    }
    // PHP's spellings of the build's own types boot.
    configure(
        &format!(" {} ", host_key_type().to_uppercase()),
        &primary_key_type().to_uppercase(),
    )
    .create()
    .boot()
    .await
    .unwrap_or_else(|error| panic!("{error}"));
}

// Laravel Rust binds a ULID upper case and PHP's `HasUlids` stores it lower case, so a cursor over
// lower-case request keys never moves: the expiry stops with an error instead of repeating a page
// forever.
#[cfg(feature = "ulid-ids")]
#[laravel::test(app = keyed)]
async fn expiring_lower_case_ulids_stops_instead_of_looping(app: Application) -> laravel::Result<()> {
    let _ = &app;
    for _ in 0..2 {
        let request = Request::factory().expired().create().await?;
        laravel::db::table("requests")
            .filter(laravel::db::col("id").eq(request.id))
            .update(laravel::db::values! { id: request.id.to_string().to_ascii_lowercase() })
            .await?;
    }
    let api = requests().await?;
    let expired = tokio::time::timeout(std::time::Duration::from_secs(30), api.expire_due(true, 1)).await;
    let Ok(expired) = expired else {
        panic!("it repeated a page forever");
    };
    // SQLite compares bytes: every lower-case key sorts after the upper-case cursor, so the walk
    // must stop with an error. PostgreSQL's default collation orders letters case-insensitively,
    // so there it may finish.
    if std::env::var("DB_CONNECTION").map_or(true, |connection| connection == "sqlite") {
        let Err(error) = expired else {
            panic!("the expiry must stop with an error, got {expired:?}");
        };
        assert!(error.to_string().contains("did not move past"), "{error}");
    }
    Ok(())
}

// Approvals keys approvers by ULID in this build and reads either case as one key (a UUID only in
// lower case, so no `uuid-ids` twin).
#[cfg(feature = "ulid-ids")]
#[laravel::test(app = keyed)]
async fn a_fake_decision_matches_the_approver_in_either_case(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let bob = reviewer("bob").await?;
    let request = make().create().await?;
    let fake = RequestsFake::new();
    let spelled = ModelRef::new(ModelRef::of(&bob).kind, other_case(&ModelRef::of(&bob).id));
    fake.approve(&request, &spelled, None).await?;
    fake.assert_approved(&request, Some(&ModelRef::of(&bob)), None);
    Ok(())
}
