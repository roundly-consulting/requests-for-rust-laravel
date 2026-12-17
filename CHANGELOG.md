# Changelog

All notable changes to `requests-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## 0.2.0 - 2026-12-17

### Changed

- Builds on Laravel Rust 0.4 (`laravel-rust = "0.4"`), `package-toolkit-for-rust-laravel` 0.2,
  `enums-for-rust-laravel` 0.2 and `approvals-for-rust-laravel` 0.2.
- **Breaking:** with `ulid-keys`, `HostKey` is `laravel::str::Ulid` (the toolkit's `LowerUlid` is
  gone); with `ulid-ids`, `RequestId` / `ApproverKey` follow approvals' `HostKey` to it too. Keys still
  bind, store and print lower case, and a mixed-case author key is still refused.

## 0.1.0 - 2026-12-16

### Changed

- Builds on Laravel Rust 0.3 (`laravel-rust = "0.3"`); migrations take 0.3's `Transaction`.
- With `ulid-keys`, `HostKey` is the toolkit's `LowerUlid` (and with `ulid-ids` the request and
  approver keys follow approvals' `LowerUlid`): ULIDs are bound and stored lower case, as PHP's
  `HasUlids` writes them, so rows the PHP twin wrote match on PostgreSQL and SQLite. An upper-case
  spelling still reads as the same key. `Request::default()` keys an unsaved request with a key that
  matches no row (`0`, the nil UUID or the zero ULID).
- Approver models implement the toolkit's `SoftDeletable` (through approvals' `GivesApprovals`):
  move `const DELETED_AT` from `impl GivesApprovals` to `impl SoftDeletable for <Model>`. A trashed
  approver still refuses a reopen.

### Added

- Requests with an author, type, title, description and JSON meta, on the `requests` table of
  `requests-for-laravel`, soft-deleted like the PHP twin's.
- Approval rounds on `approvals-for-rust-laravel`: declared approvers under a unanimous, quorum, any
  or weighted rule, ad-hoc staged pipelines and named workflow presets.
- Guarded lifecycle (new, approved, rejected, cancelled, expired): closed requests refuse changes,
  an optional enforced transition graph, and decisions checked on the locked row.
- Reopening replays the finished round, behind the approvals decision gate, and refuses when a
  declared approver is gone.
- Deadlines from `expires_at` or `REQUESTS_DEFAULT_TTL`, the `requests:expire` command, and the
  `RequestCreated`, `RequestStatusChanged`, `RequestRejected`, `RequestCancelled`,
  `RequestExpired`, `ApprovalRecorded` and `ApprovalRevoked` events.
- `HasRequests` for authors, query scopes, a factory and `RequestsFake`.
- UUID and ULID keys, as in PHP: authors with the `uuid-keys` / `ulid-keys` feature
  (`REQUESTS_KEY_TYPE`), the requests' own key with `uuid-ids` / `ulid-ids`
  (`REQUESTS_PRIMARY_KEY_TYPE`, approvals' host key, so they turn on approvals' key features).
  `HostKey`, `RequestId`, `ApproverKey`, `host_key_type()`, `primary_key_type()` and
  `parse_request_id()` name the build's types; the key settings take PHP's spellings.

### Fixed

- The fake's decision assertions match the actor's key in any spelling approvals reads as the
  same approver (a ULID in either case, `5` and `"5"`).
- `RequestsFake::create` returns `NoApplication` outside a running application instead of
  panicking on the default TTL, as the manager does.
- `expire_due` pages on the request key itself instead of the framework's integer-only
  `chunk_by_id`, so a UUID- or ULID-keyed table sweeps too.
- A listener that fails after a write committed (approvals' `ApprovalRoundOpened`, a host listener
  on `Request`) is reported, not returned: `create`, `cancel`, `expire`, `reopen` and lone decisions
  return the stored request and still fire their events, so a retry never stores a second request.
- Status writes run again (three attempts) when the database cancels them for a deadlock with a
  resolving approval.
- `RequestsError::Approvals` responds with approvals' own status (403, 409 or 422), not always 422.
- `RequestsConfig::validate()` checks a `default_ttl` set in code.
- `RequestsFake::create` gives each unsaved request its own key below zero, so its assertions tell
  two apart.

### Removed

- `From<&str> for Ttl`, which panicked on a bad value; the default is `Ttl(None)`.
