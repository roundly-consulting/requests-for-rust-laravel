use crate::actions::expire_overdue_request::ExpireOverdueRequest;
use crate::error::RequestsError;
use crate::models::Request;

/// Expires every open request whose deadline has passed, in id-ordered chunks so each expired row
/// safely leaves the scanned set (the PHP `ExpireDueRequests`). A dry run only counts the due
/// requests.
///
/// Each row is expired only if it is still open and past due when its turn comes: a request
/// decided, cancelled or expired (by an overlapping sweep) after its chunk was read is left alone,
/// and not counted. Trashed requests are skipped.
#[derive(Debug, Clone, Copy, Default)]
pub struct ExpireDueRequests;

impl ExpireDueRequests {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// How many requests it expired (on a dry run, how many are due), reading `chunk` rows at a
    /// time (at least 1).
    ///
    /// # Errors
    ///
    /// A database error, or what expiring a request fails with.
    pub async fn execute(&self, dry_run: bool, chunk: u64) -> Result<u64, RequestsError> {
        let mut count = 0;
        // Keyset pages on the key, as PHP's `chunkById` does: the framework's `chunk_by_id` takes
        // integer keys only, and a UUID / ULID request key (`uuid-ids` / `ulid-ids`) is
        // time-ordered too.
        let mut after = None;
        loop {
            let query = Request::query().filter(Request::expired()).filter(Request::kept());
            let query = match after {
                Some(last) => query.filter(Request::id.gt(last)),
                None => query,
            };
            let page = query.order_by(Request::id.asc()).limit(chunk.max(1)).get().await?;
            let Some(last) = page.last().map(|request| request.id) else {
                break;
            };
            // A key at or before the cursor means the next page would repeat this one forever: a
            // table that mixes ULID cases (rows written upper case next to `HasUlids`' lower case)
            // doesn't page in time order.
            if let Some(after) = after
                && page.iter().any(|request| request.id <= after)
            {
                return Err(laravel::Error::msg(format!(
                    "Paging [requests] stopped: the keys did not move past [{after}]. ULID keys must be stored lower case."
                ))
                .into());
            }
            for mut request in page {
                if dry_run || ExpireOverdueRequest.execute(&mut request).await? {
                    count += 1;
                }
            }
            after = Some(last);
        }
        Ok(count)
    }
}
