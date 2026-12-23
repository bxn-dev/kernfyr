use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE automation (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            state TEXT NOT NULL
        )",
    )
    .statement()
    .await?;
    Ok(())
}
