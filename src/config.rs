//! The package settings (`REQUESTS_*`).

use std::fmt;
use std::str::FromStr;

use approvals_for_rust_laravel::Flag;
use laravel::config::Section;
use package_toolkit_for_rust_laravel::config::{ConfigError, ensure_one_of};

use crate::keys;

/// The package's settings, read from the environment (the PHP twin's `config/requests.php`).
///
/// Settings the PHP twin keeps in the config file without an env variable read `REQUESTS_<KEY>`
/// here; hosts may also change them in code with `config.section_mut::<RequestsConfig>()`. A blank
/// value is not set, so the default applies. Every value is checked when the application is built
/// or boots, so a typo stops it instead of quietly falling back.
#[derive(Clone, Debug, Section)]
pub struct RequestsConfig {
    /// Run the package migration (`REQUESTS_RUN_MIGRATIONS`); off when the host copies it.
    #[env("REQUESTS_RUN_MIGRATIONS", default = true)]
    pub run_migrations: bool,

    /// The key type of the author columns (`REQUESTS_KEY_TYPE`): `bigint`, `uuid` or `ulid`
    /// (case-insensitive; blank is `bigint`). It must be the type this build stores
    /// ([`host_key_type`](crate::host_key_type)): `uuid` and `ulid` need the `uuid-keys` /
    /// `ulid-keys` feature.
    #[env("REQUESTS_KEY_TYPE", default = "bigint")]
    pub key_type: String,

    /// The requests table's own key type (`REQUESTS_PRIMARY_KEY_TYPE`): `bigint`, `uuid` or `ulid`.
    /// A request is the subject of its approval rounds, so it is approvals' host key type
    /// ([`primary_key_type`](crate::primary_key_type)): `uuid` and `ulid` need the `uuid-ids` /
    /// `ulid-ids` feature (or approvals' `uuid-keys` / `ulid-keys`).
    #[env("REQUESTS_PRIMARY_KEY_TYPE", default = "bigint")]
    pub primary_key_type: String,

    /// Enforce the lifecycle graph (`REQUESTS_ENFORCE_TRANSITIONS`: `true`/`1`/`yes`/`on` or
    /// `false`/`0`/`no`/`off`; blank is off). A closed request stays closed either way.
    #[env("REQUESTS_ENFORCE_TRANSITIONS", default = "false")]
    pub enforce_transitions: Flag,

    /// How many minutes a request created without an expiry lives (`REQUESTS_DEFAULT_TTL`, 1 to
    /// 52 560 000; blank = requests don't expire by default).
    #[env("REQUESTS_DEFAULT_TTL", default = Ttl(None))]
    pub default_ttl: Ttl,
}

impl RequestsConfig {
    /// The settings of the running application.
    ///
    /// # Panics
    ///
    /// Outside a running application, as `laravel::config()` does. [`requests()`](crate::requests)
    /// and every [`RequestsManager`](crate::RequestsManager) method check first and return an
    /// error there instead.
    pub fn current() -> Self {
        laravel::config().section::<Self>().clone()
    }

    /// Checks the settings together, as the PHP twin's strict readers do one by one.
    ///
    /// # Errors
    ///
    /// The first problem: a key type other than the one this build stores, or a default TTL set
    /// in code outside 1 to [`Ttl::MAX_MINUTES`] minutes.
    pub fn validate(&self) -> Result<(), ConfigError> {
        ensure_key_type(
            "requests.key_type",
            &self.key_type,
            keys::host_key_type(),
            "uuid-keys` or `ulid-keys",
        )?;
        ensure_key_type(
            "requests.primary_key_type",
            &self.primary_key_type,
            keys::primary_key_type(),
            "uuid-ids` or `ulid-ids",
        )?;
        if let Some(minutes) = self.default_ttl.0
            && !(1..=Ttl::MAX_MINUTES).contains(&minutes)
        {
            return Err(ConfigError::invalid(
                "requests.default_ttl",
                minutes,
                format!("a whole number of minutes between 1 and {}", Ttl::MAX_MINUTES),
            ));
        }
        Ok(())
    }

    /// Whether the lifecycle graph is enforced.
    pub fn enforcing(&self) -> bool {
        self.enforce_transitions.0
    }
}

/// `value` read as PHP's `KeyType::fromConfig` does (case-insensitive, trimmed, blank is
/// `bigint`) must be one of the three key types and the one this build stores.
fn ensure_key_type(key: &str, value: &str, stored: &str, features: &str) -> Result<(), ConfigError> {
    let key_type = match value.trim().to_ascii_lowercase() {
        blank if blank.is_empty() => "bigint".to_owned(),
        key_type => key_type,
    };
    ensure_one_of(key, &key_type, &["bigint", "uuid", "ulid"])?;
    if key_type != stored {
        return Err(ConfigError::invalid(
            key,
            value,
            format!("expected {stored}, the type this build stores (enable the `{features}` feature for another)"),
        ));
    }
    Ok(())
}

/// A default time to live in minutes (1 to a hundred years), or none (blank).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ttl(pub Option<i64>);

impl Ttl {
    /// A hundred years, in minutes: past it the figure is a typo, not a policy.
    pub const MAX_MINUTES: i64 = 52_560_000;
}

impl FromStr for Ttl {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let value = value.trim();
        if value.is_empty() {
            return Ok(Self(None));
        }
        // Digits only: `+5`, `1.5` and `-1` are not whole numbers of minutes, as in the PHP twin.
        match value.parse::<i64>() {
            Ok(minutes)
                if value.bytes().all(|byte| byte.is_ascii_digit()) && (1..=Self::MAX_MINUTES).contains(&minutes) =>
            {
                Ok(Self(Some(minutes)))
            }
            _ => Err(format!(
                "expected a whole number of minutes between 1 and {}, got [{value}]",
                Self::MAX_MINUTES
            )),
        }
    }
}

impl fmt::Display for Ttl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(minutes) => write!(formatter, "{minutes}"),
            None => Ok(()),
        }
    }
}
