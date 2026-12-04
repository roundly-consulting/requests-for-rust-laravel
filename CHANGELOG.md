# Changelog

All notable changes to `requests-for-rust-laravel` are documented in this file. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## Unreleased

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
