//! The service provider: config, translations, the API, the approver registry, the migration,
//! the command and the approvals listener.

use std::fmt;
use std::sync::Arc;

use approvals_for_rust_laravel::GivesApprovals;
use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::embed::Embedded;
use laravel::foundation::ServiceProvider;
use package_toolkit_for_rust_laravel::{reference, translation};

use crate::NAMESPACE;
use crate::config::RequestsConfig;
use crate::contract::RequestsApi;
use crate::error::RequestsError;
use crate::manager::RequestsManager;
use crate::support::approvers::Approvers;

static LANG: Embedded = laravel::embed!("resources/lang");

laravel::db::migrations!(fn migrations = "database/migrations");

type Registration = Arc<dyn Fn(&Approvers) + Send + Sync>;

/// Registers the package: config, translations, the [`RequestsApi`], the migration, the
/// `requests:expire` command, the listener that mirrors approval rounds onto requests, and the
/// approver types a reopen loads back.
///
/// ```ignore
/// providers.add(ApprovalsServiceProvider::new().approver::<User>());
/// providers.add(RequestsServiceProvider::new().approver::<User>());
/// ```
///
/// Approvals' provider must be registered too: a request's approval rounds run on it.
#[derive(Clone, Default)]
pub struct RequestsServiceProvider {
    approvers: Vec<Registration>,
}

impl fmt::Debug for RequestsServiceProvider {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RequestsServiceProvider")
            .field("approvers", &self.approvers.len())
            .finish()
    }
}

impl RequestsServiceProvider {
    /// The provider, with no approver types yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers the approver model `M`: when a reopen replays a finished round, a named approver
    /// of this type that no longer exists (or is trashed, per its `SoftDeletable::DELETED_AT`)
    /// refuses the reopen. An unregistered type can't be loaded, so it counts as existing.
    #[must_use]
    pub fn approver<M: GivesApprovals>(mut self) -> Self {
        self.approvers.push(Arc::new(Approvers::register::<M>));
        self
    }
}

impl ServiceProvider for RequestsServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        package_toolkit_for_rust_laravel::configure(config, env);
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        translation::register(NAMESPACE, &LANG);
        reference::register_default(app);
        app.instance_as(Arc::new(RequestsManager) as Arc<dyn RequestsApi>);
        let approvers = Approvers::default();
        for registration in &self.approvers {
            registration(&approvers);
        }
        app.instance(approvers);
        if app.config().section::<RequestsConfig>().run_migrations {
            app.migrations().add(migrations());
        }
    }

    // The trait's method is async; checking the settings needs no await.
    #[allow(clippy::unused_async_trait_impl)]
    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        app.config()
            .section::<RequestsConfig>()
            .validate()
            .map_err(RequestsError::InvalidConfiguration)?;
        Ok(())
    }
}
