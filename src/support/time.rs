//! The package clock: UTC, whole seconds (the PHP twin's `timestamp` columns), honouring test
//! time travel.

use laravel::time::{SignedDuration, Timestamp};

/// Now, truncated to the second.
pub(crate) fn now() -> Timestamp {
    let now = laravel::now().timestamp();
    Timestamp::from_second(now.as_second()).unwrap_or(now)
}

/// `minutes` after `instant` (saturating).
pub(crate) fn plus_minutes(instant: Timestamp, minutes: i64) -> Timestamp {
    instant
        .checked_add(SignedDuration::from_mins(minutes))
        .unwrap_or(instant)
}
