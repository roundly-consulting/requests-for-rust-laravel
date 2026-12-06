//! A status write the database cancels for a deadlock runs again. Approvals locks a round before
//! its request (its listener moves the request) while the status writer locks the request before
//! the round (a cancel closes it), so the two can deadlock on a server database. The deadlock is
//! raised here on purpose, on the first attempt of a cancel, inside its transaction: PostgreSQL
//! only, because the error must be the server's own `40P01`.

// Integer keys; `tests/string_keys.rs` covers the `uuid-*` / `ulid-*` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use std::sync::atomic::{AtomicBool, Ordering};

use approvals_for_rust_laravel::{ApprovalStatus, ApprovalsServiceProvider, RequiresApproval};
use laravel::db;
use laravel::event::Event;
use laravel::model::Updated;
use laravel::testing::prelude::*;
use requests_for_rust_laravel::{Request, Status, make, requests};

use common::{r, user};

static DEADLOCKED: AtomicBool = AtomicBool::new(false);

fn deadlocking_once() -> Application {
    testing_for_rust_laravel::app::configure(common::DIR, ApprovalsServiceProvider::new().approver::<common::User>())
        .with_providers(|providers| {
            providers.add(common::provider());
        })
        .with_envs([
            (
                "DB_CONNECTION",
                std::env::var("DB_CONNECTION").unwrap_or_else(|_| "sqlite".to_owned()),
            ),
            (
                "DATABASE_URL",
                std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite::memory:".to_owned()),
            ),
        ])
        .with_migrations(common::fixture_migrations())
        .with_events(|events, _| {
            events.listen_at_dispatch(async |event: Event<Updated<Request>>| -> laravel::Result<()> {
                if event.model.status == Status::Cancelled && !DEADLOCKED.swap(true, Ordering::SeqCst) {
                    db::default_connection()?
                        .query("DO $$ BEGIN RAISE EXCEPTION 'deadlock' USING ERRCODE = 'deadlock_detected'; END $$")
                        .update()
                        .await?;
                }
                Ok(())
            });
        })
        .refresh_database()
        .create()
}

#[laravel::test(app = deadlocking_once)]
async fn a_cancel_the_database_deadlocks_runs_again(_app: Application) -> laravel::Result<()> {
    if std::env::var("DB_CONNECTION").as_deref() != Ok("pgsql") {
        return Ok(());
    }
    let ada = r(&user("ada").await?);
    let request = make().require_approvals_from([ada]).create().await?;

    let cancelled = requests().await?.cancel(&request).await?;

    assert!(DEADLOCKED.load(Ordering::SeqCst));
    assert_eq!(cancelled.status, Status::Cancelled);
    assert_eq!(common::fresh(&request).await?.status, Status::Cancelled);
    assert_eq!(request.current_approval_status().await?, ApprovalStatus::Cancelled);
    Ok(())
}
