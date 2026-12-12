use sqlx::PgPool;

/// Applies pending migrations (embedded at compile time). Safe across
/// instances (sqlx takes an advisory lock); fails if an applied migration's
/// file has changed.
pub async fn run_migrations(pool: &PgPool) -> anyhow::Result<()> {
    let migrator = sqlx::migrate!("../../../migrations");
    migrator
        .run(pool)
        .await
        .map_err(|e| anyhow::anyhow!("database migration failed: {e}"))?;
    tracing::info!(
        migrations = migrator
            .iter()
            .filter(|m| !m.migration_type.is_down_migration())
            .count(),
        "database schema is up to date"
    );
    Ok(())
}
