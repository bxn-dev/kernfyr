use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE targets ADD COLUMN access TEXT",
        "ALTER TABLE targets ADD COLUMN backup TEXT",
        "ALTER TABLE targets ADD COLUMN backup_at INTEGER",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
