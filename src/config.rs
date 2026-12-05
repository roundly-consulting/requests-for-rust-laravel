//! The package settings (`REQUESTS_*`).

use std::fmt;
use std::str::FromStr;

use approvals_for_rust_laravel::Flag;
use laravel::config::Section;
use package_toolkit_for_rust_laravel::config::{ConfigError, ensure_one_of};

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

    /// The key type of the author columns (`REQUESTS_KEY_TYPE`): only `bigint` is supported.
    #[env("REQUESTS_KEY_TYPE", default = "bigint")]
    pub key_type: String,

    /// The requests table's own key type (`REQUESTS_PRIMARY_KEY_TYPE`): only `bigint`, because a
    /// request is an approvals subject and approvals keys its subjects as integers.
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
    /// The first problem: a key type other than `bigint`, or a default TTL set in code outside
    /// 1 to [`Ttl::MAX_MINUTES`] minutes.
    pub fn validate(&self) -> Result<(), ConfigError> {
        ensure_one_of("requests.key_type", or_bigint(&self.key_type), &["bigint"])?;
        ensure_one_of(
            "requests.primary_key_type",
            or_bigint(&self.primary_key_type),
            &["bigint"],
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

fn or_bigint(value: &str) -> &str {
    match value.trim() {
        "" => "bigint",
        value => value,
    }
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
