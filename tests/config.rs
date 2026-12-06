//! The settings: defaults, blanks, and the values that stop the application (the PHP
//! `EnvStringConfigTest` and `ConfigContractTest`).

// Integer keys; `tests/string_keys.rs` covers the `uuid-*` / `ulid-*` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]

mod common;

use laravel::testing::prelude::*;
use requests_for_rust_laravel::{Request, RequestsConfig, Ttl};

fn blanks() -> Application {
    common::create_with(&[
        ("REQUESTS_KEY_TYPE", ""),
        ("REQUESTS_PRIMARY_KEY_TYPE", " "),
        ("REQUESTS_ENFORCE_TRANSITIONS", ""),
        ("REQUESTS_DEFAULT_TTL", ""),
    ])
}

fn spelled() -> Application {
    common::create_with(&[("REQUESTS_ENFORCE_TRANSITIONS", "On"), ("REQUESTS_DEFAULT_TTL", " 90 ")])
}

fn switched_off() -> Application {
    common::create_with(&[("REQUESTS_ENFORCE_TRANSITIONS", "false")])
}

fn without_migrations() -> Application {
    common::create_with(&[("REQUESTS_RUN_MIGRATIONS", "false")])
}

#[laravel::test(app = common::create)]
async fn the_defaults_match_the_php_twin(app: Application) -> laravel::Result<()> {
    app.boot().await?;
    let config = RequestsConfig::current();
    assert!(config.run_migrations);
    assert_eq!(config.key_type, "bigint");
    assert_eq!(config.primary_key_type, "bigint");
    assert!(!config.enforcing());
    assert_eq!(config.default_ttl, Ttl(None));
    assert!(config.validate().is_ok());
    Ok(())
}

#[laravel::test(app = blanks)]
async fn blank_settings_read_as_not_set(app: Application) -> laravel::Result<()> {
    app.boot().await?;
    let config = RequestsConfig::current();
    assert!(!config.enforcing());
    assert_eq!(config.default_ttl, Ttl(None));
    assert_eq!(config.default_ttl.to_string(), "");
    assert!(config.validate().is_ok());
    Ok(())
}

#[laravel::test(app = spelled)]
async fn reads_every_spelling_of_a_switch_and_a_padded_ttl(app: Application) -> laravel::Result<()> {
    app.boot().await?;
    let config = RequestsConfig::current();
    assert!(config.enforcing());
    assert_eq!(config.default_ttl, Ttl(Some(90)));
    assert_eq!(config.default_ttl.to_string(), "90");
    Ok(())
}

#[laravel::test(app = switched_off)]
async fn reads_a_string_false_as_off(app: Application) -> laravel::Result<()> {
    app.boot().await?;
    assert!(!RequestsConfig::current().enforcing());
    Ok(())
}

#[laravel::test(app = without_migrations)]
async fn the_migration_can_be_switched_off(app: Application) -> laravel::Result<()> {
    let _ = &app;
    assert!(Request::query().count().await.is_err());
    Ok(())
}

fn boot(envs: &[(&str, &str)]) {
    let _ = common::configure_with(common::provider(), envs).create();
}

#[test]
#[should_panic(expected = "REQUESTS_ENFORCE_TRANSITIONS")]
fn a_switch_typo_stops_the_app() {
    boot(&[("REQUESTS_ENFORCE_TRANSITIONS", "maybe")]);
}

#[test]
#[should_panic(expected = "REQUESTS_DEFAULT_TTL")]
fn a_fractional_ttl_stops_the_app() {
    boot(&[("REQUESTS_DEFAULT_TTL", "1.5")]);
}

#[test]
fn the_ttl_takes_whole_minutes_in_range_only() {
    for bad in ["0", "-1", "+5", "abc", "52560001"] {
        assert!(bad.parse::<Ttl>().is_err(), "{bad}");
    }
    assert_eq!("52560000".parse::<Ttl>(), Ok(Ttl(Some(Ttl::MAX_MINUTES))));
    assert_eq!("1".parse::<Ttl>(), Ok(Ttl(Some(1))));
}

#[laravel::test]
async fn a_default_ttl_set_in_code_out_of_range_stops_the_boot() {
    for minutes in [0, -5, Ttl::MAX_MINUTES + 1] {
        let error = common::configure_with(common::provider(), &[])
            .with_config(move |config, _| {
                config.section_mut::<RequestsConfig>().default_ttl = Ttl(Some(minutes));
            })
            .create()
            .boot()
            .await
            .err()
            .unwrap_or_else(|| panic!("a default TTL of {minutes} booted"));
        assert!(error.to_string().contains("requests.default_ttl"), "{error}");
    }
}

#[laravel::test]
async fn an_unsupported_key_type_stops_the_boot() {
    common::create().boot().await.unwrap_or_else(|error| panic!("{error}"));
    for (key, value, named) in [
        ("REQUESTS_KEY_TYPE", "uuid", "requests.key_type"),
        ("REQUESTS_PRIMARY_KEY_TYPE", "ulid", "requests.primary_key_type"),
    ] {
        let error = common::configure_with(common::provider(), &[(key, value)])
            .create()
            .boot()
            .await
            .err()
            .map_or_default(|error| error.to_string());
        assert!(error.contains(named), "{key}={value}: {error}");
        assert!(error.contains("feature"), "the error names the feature: {error}");
    }
}

#[laravel::test]
async fn the_key_types_take_the_php_spellings() {
    // Case-insensitive and trimmed, as the PHP twin's `KeyType::fromConfig` reads them.
    common::configure_with(
        common::provider(),
        &[
            ("REQUESTS_KEY_TYPE", " BigInt "),
            ("REQUESTS_PRIMARY_KEY_TYPE", "BIGINT"),
        ],
    )
    .create()
    .boot()
    .await
    .unwrap_or_else(|error| panic!("{error}"));
    let error = common::configure_with(common::provider(), &[("REQUESTS_KEY_TYPE", "integer")])
        .create()
        .boot()
        .await
        .err()
        .map_or_default(|error| error.to_string());
    assert!(error.contains("requests.key_type"), "{error}");
}
