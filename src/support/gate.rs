//! The approvals engine's decision gate (`APPROVALS_AUTHORIZATION`), applied to a reopen (the PHP
//! `DecisionGate`). Reopening a decided request reaches the engine's own check only through the
//! actor's withdrawal, which is skipped once the round is over, so the gate is asked here
//! whatever state the round is in. It reads the gate the way the engine does: off unless enabled,
//! `decide-approval` unless another ability is configured.

use approvals_for_rust_laravel::{ApprovalsConfig, ApprovalsError, DecisionGate};
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::RequestsError;

/// Refuses `actor` on `subject` when the gate is on and denies it.
pub(crate) async fn authorize(actor: &ModelRef, subject: &ModelRef) -> Result<(), RequestsError> {
    let config = ApprovalsConfig::current();
    if !config.authorization.0 {
        return Ok(());
    }
    let gate = package_toolkit_for_rust_laravel::app::resolve::<dyn DecisionGate>()
        .await
        .map_err(|_| {
            ApprovalsError::InvalidConfiguration(
                "[APPROVALS_AUTHORIZATION] is on, but no DecisionGate is bound in the container.".to_owned(),
            )
        })?;
    if gate.allows(&config.authorization_ability.0, actor, subject).await? {
        Ok(())
    } else {
        Err(ApprovalsError::NotAuthorized(actor.clone()).into())
    }
}
