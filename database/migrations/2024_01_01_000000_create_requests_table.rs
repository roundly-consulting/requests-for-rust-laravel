//! One row per request: its status, author, details, declared approvers' keys and deadline.
//! Soft-deleted through `deleted_at`.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("requests", |table| {
            table.id();
            table.string("status").length(16).default("New");
            table.nullable_morphs("author");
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
