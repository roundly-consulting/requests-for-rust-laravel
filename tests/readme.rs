//! The README's usage example, run as written.

// Integer keys; `tests/string_keys.rs` covers the `uuid-*` / `ulid-*` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use laravel::testing::prelude::*;
use requests_for_rust_laravel::{HasRequests, ModelRef, Status, requests};

#[laravel::test(app = common::create)]
async fn the_readme_example_works(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::user("ada").await?;
    let manager = common::user("mia").await?;

    // README:start
    // Ada asks for leave; her manager decides.
    let request = ada
        .make_request()
        .kind("leave")
        .title("Holiday")
        .require_approvals_from([ModelRef::of(&manager)])
        .create()
        .await?;

    let request = requests()
        .await?
        .approve(&request, &ModelRef::of(&manager), Some("Enjoy!".to_owned()))
        .await?;
    // README:end

    assert_eq!(request.status, Status::Approved);
    Ok(())
}
