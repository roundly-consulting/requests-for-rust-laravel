use laravel::stream::TryStreamExt;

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
        let mut pages = Request::query()
            .filter(Request::expired())
            .filter(Request::kept())
            .chunk_by_id(chunk.max(1));
        while let Some(page) = pages.try_next().await? {
            for mut request in page {
                if dry_run || ExpireOverdueRequest.execute(&mut request).await? {
                    count += 1;
                }
            }
        }
        Ok(count)
    }
}
