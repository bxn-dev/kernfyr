use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE admin (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            password TEXT NOT NULL,
            revision TEXT NOT NULL
        )",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TABLE targets (
            id TEXT PRIMARY KEY NOT NULL,
            label TEXT NOT NULL,
            host TEXT NOT NULL COLLATE NOCASE,
            port INTEGER NOT NULL,
            pin TEXT NOT NULL UNIQUE,
            seen INTEGER NOT NULL,
            report TEXT NOT NULL,
            UNIQUE (host, port)
        )",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TABLE runs (
            target TEXT NOT NULL REFERENCES targets(id) ON DELETE CASCADE,
            job TEXT NOT NULL,
            recorded INTEGER NOT NULL,
            outcome TEXT NOT NULL,
            PRIMARY KEY (target, job)
        )",
    )
    .statement()
    .await?;
    tx.query("CREATE INDEX runs_recorded ON runs (recorded)").statement().await?;
    Ok(())
}
