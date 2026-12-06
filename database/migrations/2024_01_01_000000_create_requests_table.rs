//! One row per request: its status, author, details, declared approvers' keys and deadline.
//! Soft-deleted through `deleted_at`.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("requests", |table| {
            // `REQUESTS_PRIMARY_KEY_TYPE`: approvals' host key type, because a request is the
            // subject of its approval rounds (the `uuid-ids` / `ulid-ids` features pick it).
            match crate::keys::primary_key_type() {
                "uuid" => {
                    table.uuid("id").primary();
                }
                "ulid" => {
                    table.ulid("id").primary();
                }
                _ => {
                    table.id();
                }
            }
            table.string("status").length(16).default("New");
            // `REQUESTS_KEY_TYPE`: the `uuid-keys` / `ulid-keys` feature picks the author columns.
            #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
            table.nullable_morphs("author");
            #[cfg(feature = "uuid-keys")]
            table.nullable_uuid_morphs("author");
            #[cfg(feature = "ulid-keys")]
            table.nullable_ulid_morphs("author");
            table.string("type").nullable();
            table.string("title").nullable();
            table.text("description").nullable();
            table.jsonb("meta").nullable();
            table.jsonb("require_approvals_from").nullable();
            table.timestamp("expires_at").nullable().index();
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
