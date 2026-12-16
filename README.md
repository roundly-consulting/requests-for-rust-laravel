<!-- roundly-hero:start -->
<p align="center">
  <a href="https://roundly-consulting.com/open-source/docs/requests-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=requests-for-rust-laravel">
    <img src="https://raw.githubusercontent.com/roundly-consulting/requests-for-rust-laravel/main/art/hero.png" alt="Requests for Rust Laravel — Roundly open source" width="100%">
  </a>
</p>
<!-- roundly-hero:end -->

<!-- roundly-badges:start -->
<p align="center">
  <a href="https://crates.io/crates/requests-for-rust-laravel"><img src="https://img.shields.io/crates/v/requests-for-rust-laravel?style=flat-square&label=release" alt="Latest release"></a>
  <a href="https://docs.rs/requests-for-rust-laravel"><img src="https://img.shields.io/docsrs/requests-for-rust-laravel?style=flat-square&label=docs.rs" alt="docs.rs"></a>
  <a href="https://github.com/roundly-consulting/requests-for-rust-laravel/actions/workflows/run-tests.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/requests-for-rust-laravel/run-tests.yml?branch=main&style=flat-square&label=tests" alt="Tests"></a>
  <a href="https://github.com/roundly-consulting/requests-for-rust-laravel/actions/workflows/lint.yml"><img src="https://img.shields.io/github/actions/workflow/status/roundly-consulting/requests-for-rust-laravel/lint.yml?branch=main&style=flat-square&label=lint" alt="Lint"></a>
  <a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/donate-support%20our%20open%20source-F24E29?style=flat-square&logo=stripe&logoColor=white" alt="Donate"></a>
  <a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/patreon-become%20a%20patron-F96854?style=flat-square&logo=patreon&logoColor=white" alt="Patreon"></a>
  <a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=requests-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=flat-square&logo=bitcoin&logoColor=white" alt="Crypto"></a>
</p>
<!-- roundly-badges:end -->

# Requests for Rust Laravel

Requests that need a sign-off (leave, purchases, access) for Laravel Rust: declared approvers decide
under a unanimous, quorum, any or weighted rule, through a staged pipeline or a named workflow
preset. A guarded lifecycle keeps cancelled requests closed, reopening replays the round, and
deadlines expire requests on their own. The twin of `requests-for-laravel`, sharing its table and
messages.

## Installation

Requires Rust 1.99 and Laravel Rust 0.3. Decisions run on `approvals-for-rust-laravel`, whose
provider you register and whose `GivesApprovals` your models implement. `ModelRef` is re-exported
at the crate root:

```bash
cargo add requests-for-rust-laravel
cargo add approvals-for-rust-laravel
```

Your app's own `laravel-rust` driver feature (`database-sqlite`, `database-postgres` or
`database-mysql`) completes the build. The crate's `sqlite` / `postgres` / `mysql` features are for
standalone builds, tests and docs.rs only. Hosts keyed by UUID or ULID (`REQUESTS_KEY_TYPE`,
`REQUESTS_PRIMARY_KEY_TYPE`) enable the key features in `Cargo.toml`:

```toml
requests-for-rust-laravel = { version = "0.1", features = ["uuid-keys", "uuid-ids"] } # or "ulid-keys", "ulid-ids"
```

## Usage

Register both providers and let your users author and decide requests:

```rust
use approvals_for_rust_laravel::{ApprovalsServiceProvider, GivesApprovals, SoftDeletable};
use requests_for_rust_laravel::{HasRequests, RequestsServiceProvider};

Application::configure().with_providers(|providers| {
    providers.add(ApprovalsServiceProvider::new().approver::<User>());
    providers.add(RequestsServiceProvider::new().approver::<User>());
});

impl GivesApprovals for User {}
impl SoftDeletable for User {} // or `const DELETED_AT: Option<&'static str> = Some("deleted_at");`
impl HasRequests for User {}
```

Ada asks for leave; her manager decides:

```rust
use requests_for_rust_laravel::{ModelRef, requests};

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
```

<!-- roundly-docs:start -->
## Documentation

The full documentation (configuration, every feature and its API, and testing) lives on our
website: **[roundly-consulting.com/open-source/docs/requests-for-rust-laravel](https://roundly-consulting.com/open-source/docs/requests-for-rust-laravel?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=requests-for-rust-laravel)**

Release notes are in [CHANGELOG.md](CHANGELOG.md). To contribute, see the
[contributing guide](https://github.com/roundly-consulting/.github/blob/main/CONTRIBUTING.md).
<!-- roundly-docs:end -->

<!-- roundly-support:start -->
## Support our work

This crate is free and open source, built and maintained by
[Roundly Consulting](https://roundly-consulting.com/open-source?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=requests-for-rust-laravel).
If it saves you time, please consider supporting our open-source work — a one-time donation, a
monthly pledge on Patreon or a crypto donation helps fund maintenance, new features and new
packages.

<a href="https://donate.stripe.com/dRmeVe8FX5PF1Qd9pXcEw00"><img src="https://img.shields.io/badge/Donate-Support%20Roundly%20open%20source-F24E29?style=for-the-badge&logo=stripe&logoColor=white" alt="Donate to Roundly open source"></a>
<a href="https://www.patreon.com/cw/roundly"><img src="https://img.shields.io/badge/Patreon-Become%20a%20patron-F96854?style=for-the-badge&logo=patreon&logoColor=white" alt="Become a patron on Patreon"></a>
<a href="https://roundly-consulting.com/support-us?utm_source=github&utm_medium=readme&utm_campaign=open-source&utm_content=requests-for-rust-laravel#crypto"><img src="https://img.shields.io/badge/Crypto-BTC%20%C2%B7%20ETH%20%C2%B7%20BNB%20%C2%B7%20SOL-F7931A?style=for-the-badge&logo=bitcoin&logoColor=white" alt="Donate crypto: BTC, ETH, BNB or SOL"></a>
<!-- roundly-support:end -->

## License

The MIT License (MIT). See [LICENSE.md](LICENSE.md).
