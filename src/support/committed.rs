//! Writes whose after-commit work may fail: approvals' `ApprovalRoundOpened`, a host listener on
//! the request model.

use std::sync::{Mutex, PoisonError};

use laravel::db::{self, AfterCommitError};

use crate::error::{RequestsError, framework};

/// Runs `work` in a transaction, again from the start (up to `attempts` in all) when the database
/// cancels it for a deadlock or a serialization failure, and returns its value.
///
/// When the commit succeeded but held after-commit work failed, the write is stored: the failure
/// is reported and the committed value returned, so a caller never retries a write that already
/// happened and the package's own after-write events still fire.
pub(crate) async fn transaction<T, F>(attempts: u32, work: F) -> Result<T, RequestsError>
where
    T: Send,
    F: AsyncFnOnce() -> Result<T, RequestsError> + Clone + Send,
{
    let slot: Mutex<Option<T>> = Mutex::new(None);
    let kept = &slot;
    let outcome = db::transaction_with_attempts(attempts, async move |_tx| {
        let value = work().await.map_err(framework)?;
        *kept.lock().unwrap_or_else(PoisonError::into_inner) = Some(value);
        Ok(())
    })
    .await;
    let committed = || slot.lock().unwrap_or_else(PoisonError::into_inner).take();
    match outcome {
        Ok(()) => {
            committed().ok_or_else(|| RequestsError::Framework(laravel::Error::msg("the transaction kept no value")))
        }
        Err(error) if error.is::<AfterCommitError>() => match committed() {
            Some(value) => {
                laravel::report(error);
                Ok(value)
            }
            None => Err(RequestsError::lift(error)),
        },
        Err(error) => Err(RequestsError::lift(error)),
    }
}
