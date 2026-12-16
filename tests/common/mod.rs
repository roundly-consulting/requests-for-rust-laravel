//! Host fixtures: a `User` that authors and decides requests, with the morph name the PHP contract
//! scenario maps (`user`), and the test application (approvals' provider and the requests
//! provider).

#![allow(dead_code)]

use std::sync::Arc;

use approvals_for_rust_laravel::{ApprovalsServiceProvider, DecisionGate, GivesApprovals, SoftDeletable};
use laravel::foundation::ApplicationBuilder;
use laravel::model::{create, model};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use requests_for_rust_laravel::{HasRequests, RequestsServiceProvider};

laravel::db::migrations!(pub fn fixture_migrations = "tests/migrations");

pub const DIR: &str = env!("CARGO_MANIFEST_DIR");

#[model(table = "users", morph = "user")]
pub struct User {
    pub id: i64,
    #[default]
    pub name: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
    pub deleted_at: Option<Timestamp>,
}

impl HasRequests for User {}

impl SoftDeletable for User {
    const DELETED_AT: Option<&'static str> = Some("deleted_at");
}

impl GivesApprovals for User {
    // A user named `boss` carries five votes: the weighted rule's fixture.
    fn approval_weight(&self, _approvable: Option<&ModelRef>) -> i64 {
        if self.name == "boss" { 5 } else { 1 }
    }
}

pub fn on_sqlite() -> bool {
    std::env::var("DB_CONNECTION").map_or(true, |connection| connection == "sqlite")
}

/// The requests provider with the fixture approver registered.
pub fn provider() -> RequestsServiceProvider {
    RequestsServiceProvider::new().approver::<User>()
}

/// The test application with `provider` and extra environment.
pub fn configure_with(provider: RequestsServiceProvider, envs: &[(&str, &str)]) -> ApplicationBuilder {
    let mut all = vec![
        (
            "DB_CONNECTION".to_owned(),
            std::env::var("DB_CONNECTION").unwrap_or_else(|_| "sqlite".to_owned()),
        ),
        (
            "DATABASE_URL".to_owned(),
            std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite::memory:".to_owned()),
        ),
    ];
    all.extend(envs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())));
    testing_for_rust_laravel::app::configure(DIR, ApprovalsServiceProvider::new().approver::<User>())
        .with_providers(|providers| {
            providers.add(provider);
        })
        .with_envs(all)
        .with_migrations(fixture_migrations())
        .refresh_database()
}

pub fn configure() -> ApplicationBuilder {
    configure_with(provider(), &[])
}

pub fn create() -> Application {
    configure().create()
}

/// Settings for one test, as env pairs.
pub fn create_with(envs: &[(&str, &str)]) -> Application {
    configure_with(provider(), envs).create()
}

pub fn r<M: laravel::model::Model<Key = i64>>(model: &M) -> ModelRef {
    ModelRef::new(M::META.morph, *M::META.key.get(model))
}

pub async fn user(name: &str) -> laravel::Result<User> {
    create!(User { name: name }).await
}

/// The instant `text` (`2026-10-01T12:00:00Z`).
pub fn at(text: &str) -> Timestamp {
    text.parse()
        .unwrap_or_else(|error| panic!("bad test instant [{text}]: {error}"))
}

/// `minutes` after `instant` (negative: before).
pub fn plus_minutes(instant: Timestamp, minutes: i64) -> Timestamp {
    instant
        .checked_add(laravel::time::SignedDuration::from_mins(minutes))
        .unwrap_or(instant)
}

/// The request's latest approval round.
pub async fn latest_round(
    request: &requests_for_rust_laravel::Request,
) -> laravel::Result<approvals_for_rust_laravel::ApprovalRequest> {
    approvals_for_rust_laravel::ApprovalRequest::query()
        .filter(approvals_for_rust_laravel::ApprovalRequest::of(&request.model_ref()))
        .order_by(approvals_for_rust_laravel::ApprovalRequest::id.desc())
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("the request has no approval round"))
}

/// How many approval rounds the request has.
pub async fn round_count(request: &requests_for_rust_laravel::Request) -> laravel::Result<u64> {
    approvals_for_rust_laravel::ApprovalRequest::query()
        .filter(approvals_for_rust_laravel::ApprovalRequest::of(&request.model_ref()))
        .count()
        .await
}

/// The request as stored now.
pub async fn fresh(
    request: &requests_for_rust_laravel::Request,
) -> laravel::Result<requests_for_rust_laravel::Request> {
    requests_for_rust_laravel::Request::query()
        .find(request.id)
        .await?
        .ok_or_else(|| laravel::Error::msg("the request is gone"))
}

/// Allows `ability` to every actor except the listed ones.
pub struct Blocking {
    pub ability: &'static str,
    pub blocked: Vec<ModelRef>,
}

#[async_trait]
impl DecisionGate for Blocking {
    async fn allows(&self, ability: &str, actor: &ModelRef, _approvable: &ModelRef) -> laravel::Result<bool> {
        Ok(ability == self.ability && !self.blocked.contains(actor))
    }
}

/// Swaps in a gate allowing `ability` to everyone but `blocked`.
pub fn gate(app: &Application, ability: &'static str, blocked: Vec<ModelRef>) {
    app.swap_as(Arc::new(Blocking { ability, blocked }) as Arc<dyn DecisionGate>);
}

/// The app with approvals' decision gate on (allowing everyone until [`gate`] swaps it), and
/// `envs` on top.
pub fn create_gated(envs: &[(&str, &str)]) -> Application {
    let mut all = vec![("APPROVALS_AUTHORIZATION", "true")];
    all.extend_from_slice(envs);
    configure_with(provider(), &all)
        .with_services(|app| {
            app.instance_as(Arc::new(Blocking {
                ability: "decide-approval",
                blocked: Vec::new(),
            }) as Arc<dyn DecisionGate>);
        })
        .create()
}
