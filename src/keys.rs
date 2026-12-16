//! The key types, chosen at build time because a model's field types can't follow runtime config:
//!
//! - [`HostKey`], the author columns (the PHP twin's `requests.key_type`): an integer, or a UUID /
//!   ULID with the `uuid-keys` / `ulid-keys` feature;
//! - [`RequestId`], the requests table's own key (`requests.primary_key_type`). A request is an
//!   approvals subject, so it is approvals' host key: an integer, or a UUID / ULID with the
//!   `uuid-ids` / `ulid-ids` feature, which turns on approvals' `uuid-keys` / `ulid-keys`;
//! - [`ApproverKey`], a declared approver's key, approvals' host key too.

use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
use serde_json::Value;

use crate::error::RequestsError;

#[cfg(all(feature = "ulid-keys", feature = "uuid-keys"))]
compile_error!("enable one of the `ulid-keys` and `uuid-keys` features, not both");

#[cfg(all(feature = "ulid-ids", feature = "uuid-ids"))]
compile_error!("enable one of the `ulid-ids` and `uuid-ids` features, not both");

/// An author's key as the `author_id` column stores it: an integer, or a ULID / UUID with the
/// `ulid-keys` / `uuid-keys` feature (`REQUESTS_KEY_TYPE`).
#[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
pub type HostKey = i64;
/// An author's key (the `ulid-keys` feature): the toolkit's `LowerUlid`, bound and stored lower
/// case as PHP's `HasUlids` writes it.
#[cfg(feature = "ulid-keys")]
pub type HostKey = package_toolkit_for_rust_laravel::ulid::LowerUlid;
/// An author's key (the `uuid-keys` feature).
#[cfg(feature = "uuid-keys")]
pub type HostKey = laravel::str::Uuid;

/// The requests table's own key (`REQUESTS_PRIMARY_KEY_TYPE`): approvals' host key, because a
/// request is the subject of its approval rounds. An integer, or a UUID / ULID once approvals is
/// built with `uuid-keys` / `ulid-keys` (this crate's `uuid-ids` / `ulid-ids` turn them on).
pub type RequestId = approvals_for_rust_laravel::HostKey;

/// A declared approver's key, as approvals stores it.
pub type ApproverKey = approvals_for_rust_laravel::HostKey;

/// The author key type this build stores (`bigint`, `ulid` or `uuid`): what `REQUESTS_KEY_TYPE`
/// must say.
#[must_use]
pub const fn host_key_type() -> &'static str {
    if cfg!(feature = "ulid-keys") {
        "ulid"
    } else if cfg!(feature = "uuid-keys") {
        "uuid"
    } else {
        "bigint"
    }
}

/// The requests table's key type this build stores (`bigint`, `ulid` or `uuid`, approvals' host
/// key type): what `REQUESTS_PRIMARY_KEY_TYPE` must say.
#[must_use]
pub const fn primary_key_type() -> &'static str {
    approvals_for_rust_laravel::host_key_type()
}

/// A key type in an error message: `integer`, `ULID` or `UUID`.
pub(crate) const fn described(key_type: &str) -> &'static str {
    match key_type.as_bytes() {
        b"ulid" => "ULID",
        b"uuid" => "UUID",
        _ => "integer",
    }
}

/// The keys `UnsupportedKey` names as accepted: `integer`, `UUID` or `ULID` when authors and
/// approvers share a key type, else both (`UUID author and integer approver`).
pub(crate) fn accepted() -> String {
    let (author, approver) = (host_key_type(), primary_key_type());
    if author == approver {
        described(author).to_owned()
    } else {
        format!("{} author and {} approver", described(author), described(approver))
    }
}

/// `key` as an author key, only in a canonical spelling, so one row never answers to many keys:
/// an integer as `5` or `"5"` (never `"05"`, `"+5"`, `" 5"`); a UUID in its lowercase hyphenated
/// form; a ULID in its 26 characters, all lower case (as PHP's `HasUlids` and this build store it)
/// or all upper case (as `Ulid` prints it), never mixed.
#[must_use]
pub fn parse(key: &RefKey) -> Option<HostKey> {
    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    {
        key.as_int()
    }
    #[cfg(feature = "uuid-keys")]
    {
        match key {
            RefKey::String(id) => id.parse::<HostKey>().ok().filter(|uuid| uuid.to_string() == *id),
            RefKey::Int(_) => None,
        }
    }
    #[cfg(feature = "ulid-keys")]
    {
        match key {
            RefKey::String(id) if *id == id.to_ascii_uppercase() || *id == id.to_ascii_lowercase() => id
                .parse::<HostKey>()
                .ok()
                .filter(|ulid| ulid.to_string().eq_ignore_ascii_case(id)),
            _ => None,
        }
    }
}

/// The author key of `model`.
///
/// # Errors
///
/// [`RequestsError::UnsupportedKey`] for a key the author columns don't store.
pub(crate) fn author_key(model: &ModelRef) -> Result<HostKey, RequestsError> {
    parse(&model.id).ok_or_else(|| RequestsError::UnsupportedKey(model.clone()))
}

/// The approver key of `model` (approvals' host key).
///
/// # Errors
///
/// [`RequestsError::UnsupportedKey`] for a key approvals doesn't store.
pub(crate) fn approver_key(model: &ModelRef) -> Result<ApproverKey, RequestsError> {
    approvals_for_rust_laravel::support::keys::parse(&model.id)
        .ok_or_else(|| RequestsError::UnsupportedKey(model.clone()))
}

/// A stored approver key as it goes into the `require_approvals_from` JSON column: a number, or
/// the UUID / ULID text.
pub(crate) fn approver_json(id: ApproverKey) -> Value {
    serde_json::to_value(RefKey::from(id)).unwrap_or(Value::Null)
}

/// An approver key read back from the `require_approvals_from` column; `None` for an entry this
/// build doesn't store.
pub(crate) fn approver_from_json(value: &Value) -> Option<ApproverKey> {
    let key = match value {
        Value::Number(number) => RefKey::Int(number.as_i64()?),
        Value::String(text) => RefKey::String(text.clone()),
        _ => return None,
    };
    approvals_for_rust_laravel::support::keys::parse(&key)
}

/// The key the fake gives its `n`th unsaved request: `-1`, `-2`, … (never a stored row's), or a
/// fresh UUID / ULID in a string-keyed build.
pub(crate) fn unsaved_id(n: i64) -> RequestId {
    [
        RefKey::Int(-(n + 1)),
        RefKey::from(laravel::str::uuid7()),
        RefKey::from(laravel::str::ulid()),
    ]
    .iter()
    .find_map(parse_request_id)
    .unwrap_or_else(<RequestId as Unmatched>::unmatched)
}

/// A key of each type this crate stores that matches no row (`0`, the nil UUID, the zero ULID):
/// an unsaved request's key. The toolkit's `LowerUlid` has no `Default`.
pub(crate) trait Unmatched {
    /// The key that matches no row.
    fn unmatched() -> Self;
}

impl Unmatched for i64 {
    fn unmatched() -> Self {
        0
    }
}

impl Unmatched for laravel::str::Uuid {
    fn unmatched() -> Self {
        Self::nil()
    }
}

impl Unmatched for package_toolkit_for_rust_laravel::ulid::LowerUlid {
    fn unmatched() -> Self {
        laravel::str::Ulid::from(0_u128).into()
    }
}

/// A request key given as text (a route segment, a `ModelRef`): canonical spellings only.
#[must_use]
pub fn parse_request_id(key: &RefKey) -> Option<RequestId> {
    approvals_for_rust_laravel::support::keys::parse(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_types_are_named() {
        assert_eq!(described("bigint"), "integer");
        assert_eq!(described("uuid"), "UUID");
        assert_eq!(described("ulid"), "ULID");
        assert_eq!(primary_key_type(), approvals_for_rust_laravel::host_key_type());
    }

    #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
    #[test]
    fn integer_author_keys_are_canonical() {
        assert_eq!(parse(&RefKey::Int(7)), Some(7));
        assert_eq!(parse(&RefKey::String("7".into())), Some(7));
        for spelling in ["05", "+5", " 5", "abc"] {
            assert_eq!(parse(&RefKey::String(spelling.into())), None, "{spelling}");
        }
        assert_eq!(host_key_type(), "bigint");
    }

    #[cfg(feature = "uuid-keys")]
    #[test]
    fn uuid_author_keys_are_canonical() {
        let spelled = "0193b6a2-6f1e-7c3a-9d2b-4c5e6f708192";
        assert_eq!(
            parse(&RefKey::String(spelled.into()))
                .map(|id| id.to_string())
                .as_deref(),
            Some(spelled)
        );
        assert_eq!(parse(&RefKey::String(spelled.to_uppercase())), None);
        assert_eq!(parse(&RefKey::Int(5)), None);
        assert_eq!(host_key_type(), "uuid");
    }

    #[cfg(feature = "ulid-keys")]
    #[test]
    fn ulid_author_keys_are_canonical() {
        let spelled = "01HZY3M5Q8V2N4K6R9T0W1X2Y3";
        let parsed = parse(&RefKey::String(spelled.into()));
        // Stored and printed lower case, as PHP's `HasUlids` writes it: the same key.
        assert_eq!(parsed.map(|id| id.to_string()), Some(spelled.to_lowercase()));
        assert_eq!(parse(&RefKey::String(spelled.to_lowercase())), parsed);
        assert_eq!(parse(&RefKey::String("01HZY3M5Q8V2N4K6R9T0W1x2y3".into())), None);
        assert_eq!(parse(&RefKey::Int(5)), None);
        assert_eq!(host_key_type(), "ulid");
    }

    #[test]
    fn approver_keys_round_trip_through_json() {
        let id = approvals_for_rust_laravel::support::keys::parse(&json_sample());
        let id = id.unwrap_or_else(|| panic!("a sample key"));
        assert_eq!(approver_from_json(&approver_json(id)), Some(id));
        assert_eq!(approver_from_json(&Value::Bool(true)), None);
        assert_eq!(approver_from_json(&serde_json::json!(1.5)), None);
    }

    fn json_sample() -> RefKey {
        match approvals_for_rust_laravel::host_key_type() {
            "uuid" => RefKey::String("0193b6a2-6f1e-7c3a-9d2b-4c5e6f708192".into()),
            "ulid" => RefKey::String("01HZY3M5Q8V2N4K6R9T0W1X2Y3".into()),
            _ => RefKey::Int(42),
        }
    }
}
