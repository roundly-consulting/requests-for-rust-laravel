//! The `requests:expire` console command, with the PHP twin's name, options and messages.

use approvals_for_rust_laravel::{Sweep, approvals};
use laravel::console::{Console, command};
use laravel::model::Model;

use crate::error::RequestsError;
use crate::helper::api;
use crate::models::Request;

/// The chunk size as PHP's `(int)` cast reads it: an optional sign and the leading digits, `0`
/// when there are none.
fn php_int(value: &str) -> i64 {
    let value = value.trim_start();
    let (sign, digits) = match value.as_bytes().first() {
        Some(b'-') => (-1, &value[1..]),
        Some(b'+') => (1, &value[1..]),
        _ => (1, value),
    };
    let end = digits.bytes().take_while(u8::is_ascii_digit).count();
    digits[..end].parse::<i64>().map_or(0, |number| sign * number)
}

/// Expire open requests whose expiry deadline has passed.
#[command("requests:expire")]
pub async fn expire(
    /// Report what would expire without changing anything.
    #[arg(long)]
    dry_run: bool,
    /// Number of requests processed per batch.
    #[arg(long, default_value = "500", allow_hyphen_values = true)]
    chunk: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let chunk = u64::try_from(php_int(&chunk).max(1)).unwrap_or(1);
    let count = api().await?.expire_due(dry_run, chunk).await?;
    console.line(if dry_run {
        format!("Would expire {count} request(s).")
    } else {
        format!("Expired {count} request(s).")
    });
    if !dry_run {
        // Lapse the approval decisions on requests whose own expiry has passed, only those: the
        // rest of the app's approvals are its own to sweep.
        let lapsed = approvals()
            .await?
            .expire(Sweep::now().of_type(Request::META.morph))
            .await
            .map_err(RequestsError::from)?;
        if lapsed > 0 {
            console.line(format!("Lapsed {lapsed} expired approval decision(s)."));
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_chunk_as_php_casts_it() {
        assert_eq!(php_int("250"), 250);
        assert_eq!(php_int("12abc"), 12);
        assert_eq!(php_int("abc"), 0);
        assert_eq!(php_int("-5"), -5);
        assert_eq!(php_int("+7"), 7);
        assert_eq!(php_int(""), 0);
    }
}
