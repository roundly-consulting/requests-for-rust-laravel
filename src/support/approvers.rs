//! The approver types registered with the provider: how to tell whether a named approver still
//! exists when a reopen replays its round.

use std::collections::BTreeMap;
use std::pin::Pin;
use std::sync::{Arc, RwLock};

use approvals_for_rust_laravel::GivesApprovals;
use laravel::db::col;
use package_toolkit_for_rust_laravel::database;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::RequestsError;
use crate::keys::{self, ApproverKey};

type Boxed<T> = Pin<Box<dyn Future<Output = laravel::Result<T>> + Send>>;
type ExistsFn = fn(ApproverKey) -> Boxed<bool>;

/// The registry, one entry per morph name.
#[derive(Default)]
pub struct Approvers {
    entries: RwLock<BTreeMap<&'static str, ExistsFn>>,
}

impl std::fmt::Debug for Approvers {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self
            .entries
            .read()
            .map_or_else(|_| Vec::new(), |entries| entries.keys().copied().collect());
        formatter.debug_struct("Approvers").field("models", &names).finish()
    }
}

impl Approvers {
    /// Registers `M`.
    pub(crate) fn register<M: GivesApprovals>(&self) {
        if let Ok(mut entries) = self.entries.write() {
            entries.insert(M::META.morph, exists::<M>);
        }
    }

    /// Whether `approver` still exists (a trashed one doesn't). An unregistered type can't be
    /// loaded, so it counts as existing, as in approvals; a key approvals doesn't store never
    /// exists.
    pub(crate) async fn exists(&self, approver: &ModelRef) -> Result<bool, RequestsError> {
        let Ok(id) = keys::approver_key(approver) else {
            return Ok(false);
        };
        let entry = self
            .entries
            .read()
            .ok()
            .and_then(|entries| entries.get(approver.kind.as_str()).copied());
        match entry {
            Some(load) => Ok(load(id).await?),
            None => Ok(true),
        }
    }
}

fn exists<M: GivesApprovals>(id: ApproverKey) -> Boxed<bool> {
    Box::pin(async move {
        let query = database::query::<M>().filter(col(format!("{}.{}", M::META.table, M::META.key.name())).eq(id));
        let query = match <M as GivesApprovals>::DELETED_AT {
            Some(column) => query.filter(col(format!("{}.{column}", M::META.table)).is_null()),
            None => query,
        };
        Ok(query.first().await?.is_some())
    })
}

/// The running application's registry (an empty one when the provider didn't run).
pub(crate) async fn registry() -> Arc<Approvers> {
    match package_toolkit_for_rust_laravel::app::resolve::<Approvers>().await {
        Ok(approvers) => Arc::from(approvers),
        Err(_) => Arc::new(Approvers::default()),
    }
}
