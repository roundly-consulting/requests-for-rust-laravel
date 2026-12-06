use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Authors: `REQUESTS_KEY_TYPE` (the `uuid-keys` / `ulid-keys` features).
    tx.schema()
        .create("members", |table| {
            #[cfg(not(any(feature = "ulid-keys", feature = "uuid-keys")))]
            table.id();
            #[cfg(feature = "uuid-keys")]
            table.uuid("id").primary();
            #[cfg(feature = "ulid-keys")]
            table.ulid("id").primary();
            table.string("name").default("member");
            table.timestamps();
        })
        .await?;
    // Approvers: approvals' host key type (the `uuid-ids` / `ulid-ids` features).
    tx.schema()
        .create("reviewers", |table| {
            match requests_for_rust_laravel::primary_key_type() {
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
            table.string("name").default("reviewer");
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
