//! Migraciones versionadas (D-20).
//!
//! Requisitos no negociables (RNF-10):
//!  1. Apénd-only e inmutables: un archivo publicado jamás se edita.
//!  2. Checksum por migración (sha256 embebido por build.rs) → detecta alteración.
//!  3. Backup automático previo (con checkpoint de WAL), retención de los últimos 3.
//!  4. Una transacción por migración; fallo → rollback y arranque aborta.
//!  5. Forward-only: no hay down migrations.
//!  6. Verificación de invariantes post-migración (tablas + FTS5).

use std::path::Path;

use sqlx::SqlitePool;

use crate::errors::AppError;
use crate::infrastructure::clock::Clock;

// Generado por build.rs a partir de migrations/*.sql (checksums incluidos).
include!(concat!(env!("OUT_DIR"), "/generated_migrations.rs"));

/// Cuántos backups conservar.
const BACKUP_RETENTION: usize = 3;

#[derive(Debug, Clone, Copy)]
pub enum MigrationOutcome {
    /// El esquema ya estaba en la última versión.
    UpToDate,
    /// Se migró de `from` a `to`.
    Migrated { from: i64, to: i64 },
}

/// Deja el esquema en la última versión, o falla sin romper datos.
///
/// # Errors
/// - [`AppError`] con código `migration.checksum_mismatch` si una migración ya
///   aplicada no coincide con su checksum (archivo alterado).
/// - [`AppError`] con código `migration.invariant` si faltan tablas o FTS5.
pub async fn ensure_schema(
    pool: &SqlitePool,
    db_path: &Path,
    clock: &dyn Clock,
) -> Result<MigrationOutcome, AppError> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS schema_version (
            version     INTEGER PRIMARY KEY,
            name        TEXT    NOT NULL,
            checksum    TEXT    NOT NULL,
            applied_at  TEXT    NOT NULL
         )",
    )
    .execute(pool)
    .await?;

    let current: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(version), 0) FROM schema_version")
        .fetch_one(pool)
        .await?;

    verify_applied_checksums(pool, current).await?;

    let pending: Vec<&MigrationDef> = MIGRATIONS
        .iter()
        .filter(|migration| migration.version > current)
        .collect();

    if pending.is_empty() {
        return Ok(MigrationOutcome::UpToDate);
    }

    backup_database(pool, db_path, clock).await?;

    for migration in &pending {
        tracing::info!(
            version = migration.version,
            name = migration.name,
            "aplicando migración"
        );
        apply_migration(pool, migration, clock).await?;
    }

    verify_invariants(pool).await?;

    let to = MIGRATIONS
        .last()
        .map(|migration| migration.version)
        .unwrap_or(current);

    Ok(MigrationOutcome::Migrated { from: current, to })
}

/// Requisito 2: compara el checksum almacenado vs. el embebido de cada
/// migración ya aplicada. Si difieren, alguien editó un archivo publicado.
async fn verify_applied_checksums(pool: &SqlitePool, current: i64) -> Result<(), AppError> {
    for migration in MIGRATIONS {
        if migration.version > current {
            continue;
        }
        let stored: Option<String> =
            sqlx::query_scalar("SELECT checksum FROM schema_version WHERE version = ?1")
                .bind(migration.version)
                .fetch_optional(pool)
                .await?;

        if stored.as_deref() != Some(migration.checksum) {
            return Err(AppError::fatal(
                "migration.checksum_mismatch",
                format!(
                    "la migración {} (v{}) fue alterada o su checksum no coincide",
                    migration.name, migration.version
                ),
            ));
        }
    }
    Ok(())
}

/// Requisito 4: una migración = una transacción.
async fn apply_migration(
    pool: &SqlitePool,
    migration: &MigrationDef,
    clock: &dyn Clock,
) -> Result<(), AppError> {
    let mut transaction = pool.begin().await?;

    sqlx::raw_sql(migration.sql)
        .execute(&mut *transaction)
        .await?;

    sqlx::query(
        "INSERT INTO schema_version (version, name, checksum, applied_at)
         VALUES (?1, ?2, ?3, ?4)",
    )
    .bind(migration.version)
    .bind(migration.name)
    .bind(migration.checksum)
    .bind(clock.now_iso())
    .execute(&mut *transaction)
    .await?;

    transaction.commit().await?;
    Ok(())
}

/// Requisito 3: checkpoint del WAL y copia del archivo, conservando 3 copias.
async fn backup_database(
    pool: &SqlitePool,
    db_path: &Path,
    clock: &dyn Clock,
) -> Result<(), AppError> {
    // Pasa el contenido del -wal al archivo principal para una copia consistente.
    sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
        .execute(pool)
        .await?;

    let backup_dir = db_path
        .parent()
        .ok_or_else(|| AppError::fatal("migration.path", "la base no tiene directorio padre"))?
        .join("backups");
    std::fs::create_dir_all(&backup_dir)?;

    let stamp = clock.now_iso().replace([':', '.'], "-");
    let backup_name = format!("pre-migrate-{stamp}.db");
    std::fs::copy(db_path, backup_dir.join(backup_name))?;

    retain_last_n(&backup_dir, BACKUP_RETENTION);
    Ok(())
}

/// Elimina los backups más viejos, conservando los `n` más recientes.
/// Falla de forma no fatal: un backup de más o de menos no debe romper el arranque.
fn retain_last_n(backup_dir: &Path, n: usize) {
    let Ok(entries) = std::fs::read_dir(backup_dir) else {
        return;
    };

    let mut backups: Vec<(std::time::SystemTime, std::path::PathBuf)> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            entry
                .metadata()
                .ok()
                .and_then(|metadata| metadata.modified().ok())
                .map(|modified| (modified, entry.path()))
        })
        .collect();

    backups.sort_by(|(left_time, _), (right_time, _)| right_time.cmp(left_time));

    for (_, path) in backups.into_iter().skip(n) {
        if let Err(error) = std::fs::remove_file(&path) {
            tracing::warn!(path = %path.display(), %error, "no se pudo purgar el backup");
        }
    }
}

/// Requisito 6: el esquema quedó completo y FTS5 operativo (spike R-01).
async fn verify_invariants(pool: &SqlitePool) -> Result<(), AppError> {
    const EXPECTED_TABLES: i64 = 9;
    let tables: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master
         WHERE type = 'table'
           AND name IN ('prompt', 'prompt_version', 'prompt_tag', 'tag', 'category',
                        'usage_event', 'app_setting', 'prompt_fts', 'schema_version')",
    )
    .fetch_one(pool)
    .await?;

    if tables != EXPECTED_TABLES {
        return Err(AppError::fatal(
            "migration.invariant",
            format!("faltan tablas esperadas: {tables}/{EXPECTED_TABLES}"),
        ));
    }

    let fts5: i64 = sqlx::query_scalar("SELECT sqlite_compileoption_used('ENABLE_FTS5')")
        .fetch_one(pool)
        .await?;

    if fts5 != 1 {
        return Err(AppError::fatal(
            "migration.fts5",
            "FTS5 no está habilitado en esta build de SQLite; la búsqueda no puede funcionar",
        ));
    }

    Ok(())
}
