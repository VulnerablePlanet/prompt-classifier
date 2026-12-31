//! Migraciones versionadas (D-20).
//!
//! Requisitos no negociables (RNF-10):
//!  1. Apénd-only e inmutables: un archivo publicado jamás se edita.
//!  2. Checksum por migración (sha256 embebido por build.rs) → detecta alteración.
//!  3. Backup automático previo (`VACUUM INTO`, consistente), retención de los últimos 3.
//!  4. Una transacción por migración; fallo → rollback y arranque aborta.
//!  5. Forward-only: no hay down migrations.
//!  6. Verificación de invariantes post-migración (tablas + FTS5).

use std::path::Path;

use sqlx::{Connection, SqliteConnection, SqlitePool};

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
/// Todo el proceso usa UNA sola conexión. Cada conexión guarda en memoria su
/// copia del esquema y SQLite no la refresca antes de rechazar un `ALTER TABLE
/// … RENAME COLUMN`: si cada migración pidiera la suya al pool, una renombrada
/// podría caer en una conexión que aún no vio la columna creada desde otra y
/// fallar con `no such column`.
///
/// # Errors
/// - [`AppError`] con código `migration.checksum_mismatch` si una migración ya
///   aplicada no coincide con su checksum (archivo alterado).
/// - [`AppError`] con código `migration.newer_schema` si la base ya está en una
///   versión que este binario no conoce (downgrade de la app).
/// - [`AppError`] con código `migration.invariant` si faltan tablas o FTS5.
pub async fn ensure_schema<C: Clock + ?Sized>(
    pool: &SqlitePool,
    db_path: &Path,
    clock: &C,
) -> Result<MigrationOutcome, AppError> {
    let mut conn = pool.acquire().await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS schema_version (
            version     INTEGER PRIMARY KEY,
            name        TEXT    NOT NULL,
            checksum    TEXT    NOT NULL,
            applied_at  TEXT    NOT NULL
         )",
    )
    .execute(&mut *conn)
    .await?;

    let current: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(version), 0) FROM schema_version")
        .fetch_one(&mut *conn)
        .await?;

    // Downgrade: la base la migró una versión más nueva de la app. Seguir
    // arrancaría sobre un esquema desconocido para este binario.
    let latest = MIGRATIONS.last().map_or(0, |migration| migration.version);
    if current > latest {
        return Err(AppError::fatal(
            "migration.newer_schema",
            format!(
                "la base está en la versión {current} del esquema y esta versión de la app \
                 solo conoce hasta la {latest}"
            ),
        ));
    }

    verify_applied_checksums(&mut conn, current).await?;

    let pending: Vec<&MigrationDef> = MIGRATIONS
        .iter()
        .filter(|migration| migration.version > current)
        .collect();

    if pending.is_empty() {
        verify_invariants(&mut conn).await?;
        return Ok(MigrationOutcome::UpToDate);
    }

    if current > 0 {
        backup_database(&mut conn, db_path, clock).await?;
    }

    for migration in &pending {
        tracing::info!(
            version = migration.version,
            name = migration.name,
            "aplicando migración"
        );
        apply_migration(&mut conn, migration, clock).await?;
    }

    verify_invariants(&mut conn).await?;

    Ok(MigrationOutcome::Migrated {
        from: current,
        to: latest,
    })
}

/// Requisito 2: compara el checksum almacenado vs. el embebido de cada
/// migración ya aplicada. Si difieren, alguien editó un archivo publicado.
async fn verify_applied_checksums(
    conn: &mut SqliteConnection,
    current: i64,
) -> Result<(), AppError> {
    for migration in MIGRATIONS {
        if migration.version > current {
            continue;
        }
        let stored: Option<String> =
            sqlx::query_scalar("SELECT checksum FROM schema_version WHERE version = ?1")
                .bind(migration.version)
                .fetch_optional(&mut *conn)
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
async fn apply_migration<C: Clock + ?Sized>(
    conn: &mut SqliteConnection,
    migration: &MigrationDef,
    clock: &C,
) -> Result<(), AppError> {
    // `BEGIN IMMEDIATE`: si otra instancia de la app migra a la vez, una espera
    // a la otra en lugar de fallar a mitad de camino.
    let mut transaction = conn.begin_with("BEGIN IMMEDIATE").await?;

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

/// Requisito 3: copia consistente de la base, conservando 3 copias.
///
/// `VACUUM INTO` la hace el propio SQLite desde una transacción de lectura:
/// incluye lo que siga en el `-wal` y no depende de que nadie escriba mientras
/// se copia el archivo (lo que sí exigía `std::fs::copy`).
async fn backup_database<C: Clock + ?Sized>(
    conn: &mut SqliteConnection,
    db_path: &Path,
    clock: &C,
) -> Result<(), AppError> {
    let backup_dir = db_path
        .parent()
        .ok_or_else(|| AppError::fatal("migration.path", "la base no tiene directorio padre"))?
        .join("backups");
    std::fs::create_dir_all(&backup_dir)?;

    let stamp = clock.now_iso().replace([':', '.'], "-");
    let backup_path = backup_dir.join(format!("pre-migrate-{stamp}.db"));
    let target = backup_path
        .to_str()
        .ok_or_else(|| AppError::fatal("migration.path", "la ruta del backup no es UTF-8"))?
        .to_owned();

    sqlx::query("VACUUM INTO ?1")
        .bind(target)
        .execute(&mut *conn)
        .await?;

    retain_last_n(&backup_dir, BACKUP_RETENTION);
    Ok(())
}

/// `true` solo para los respaldos automáticos que crea el migrador
/// (`pre-migrate-*.db`). Cualquier otro archivo de `backups/` es del usuario y
/// no debe purgarse ni restaurarse por accidente.
fn is_migration_backup(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("pre-migrate-"))
        && path.extension().is_some_and(|ext| ext == "db")
}

/// Elimina los backups más viejos, conservando los `n` más recientes.
/// Falla de forma no fatal: un backup de más o de menos no debe romper el arranque.
fn retain_last_n(backup_dir: &Path, n: usize) {
    let Ok(entries) = std::fs::read_dir(backup_dir) else {
        return;
    };

    let mut backups: Vec<(std::time::SystemTime, std::path::PathBuf)> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| is_migration_backup(&entry.path()))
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

/// Devuelve la ruta del respaldo automático más reciente, si existe.
#[must_use]
pub fn latest_backup(db_path: &Path) -> Option<std::path::PathBuf> {
    let backup_dir = db_path.parent()?.join("backups");
    let entries = std::fs::read_dir(&backup_dir).ok()?;

    entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| is_migration_backup(&entry.path()))
        .filter_map(|entry| {
            entry
                .metadata()
                .ok()
                .and_then(|meta| meta.modified().ok())
                .map(|modified| (modified, entry.path()))
        })
        .max_by(|(left_time, _), (right_time, _)| left_time.cmp(right_time))
        .map(|(_, path)| path)
}

/// Restaura el respaldo más reciente sobre `db_path` (modo recuperación, H-06).
///
/// Devuelve `Ok(true)` si se restauró un respaldo, o `Ok(false)` si no había ninguno.
///
/// # Errors
/// [`AppError`] `storage.io` si falla la copia o la limpieza de archivos WAL.
pub fn restore_latest_backup(db_path: &Path) -> Result<bool, AppError> {
    let Some(backup_path) = latest_backup(db_path) else {
        return Ok(false);
    };

    // Copiar primero a un archivo temporal y renombrar atómicamente garantiza
    // un inodo nuevo en POSIX: si un hilo worker de sqlx recién cerrado aún
    // hace checkpoint de un fd antiguo, no corrompe el archivo restaurado.
    let mut temp_name = db_path.as_os_str().to_os_string();
    temp_name.push(".restoring");
    let temp_path = std::path::PathBuf::from(temp_name);
    retry_on_sharing_violation(|| std::fs::copy(&backup_path, &temp_path).map(|_| ()))?;

    // Quitar `-wal` y `-shm` previos evita que SQLite aplique páginas corruptas
    // sobre el respaldo recién copiado. En Windows los hilos worker de sqlx
    // pueden tardar unos milisegundos en soltar el descriptor tras `close()`.
    for suffix in ["-wal", "-shm"] {
        let mut sidecar = db_path.as_os_str().to_os_string();
        sidecar.push(suffix);
        let sidecar_path = std::path::PathBuf::from(sidecar);
        match retry_on_sharing_violation(|| std::fs::remove_file(&sidecar_path)) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }

    retry_on_sharing_violation(|| std::fs::rename(&temp_path, db_path))?;
    tracing::info!(backup = %backup_path.display(), "base restaurada desde respaldo");
    Ok(true)
}

fn retry_on_sharing_violation<F>(mut op: F) -> std::io::Result<()>
where
    F: FnMut() -> std::io::Result<()>,
{
    const MAX_ATTEMPTS: usize = 100;
    const DELAY: std::time::Duration = std::time::Duration::from_millis(100);

    for attempt in 1..=MAX_ATTEMPTS {
        match op() {
            Ok(()) => return Ok(()),
            Err(error) if attempt < MAX_ATTEMPTS && is_transient_lock(&error) => {
                std::thread::sleep(DELAY);
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn is_transient_lock(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::PermissionDenied
        || matches!(error.raw_os_error(), Some(32 | 33))
}

/// Requisito 6: el esquema quedó completo, íntegro y con FTS5 operativo (spike R-01).
async fn verify_invariants(conn: &mut SqliteConnection) -> Result<(), AppError> {
    let quick_check: String = sqlx::query_scalar("PRAGMA quick_check(1)")
        .fetch_one(&mut *conn)
        .await?;
    if quick_check != "ok" {
        return Err(AppError::fatal(
            "migration.invariant",
            format!("integridad de SQLite comprometida: {quick_check}"),
        ));
    }

    const EXPECTED_TABLES: i64 = 11;
    let tables: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master
         WHERE type = 'table'
           AND name IN ('prompt', 'prompt_version', 'prompt_tag', 'tag', 'category',
                        'usage_event', 'app_setting', 'prompt_fts', 'schema_version',
                        'outbox', 'sync_state')",
    )
    .fetch_one(&mut *conn)
    .await?;

    if tables != EXPECTED_TABLES {
        return Err(AppError::fatal(
            "migration.invariant",
            format!("faltan tablas esperadas: {tables}/{EXPECTED_TABLES}"),
        ));
    }

    let fts5: i64 = sqlx::query_scalar("SELECT sqlite_compileoption_used('ENABLE_FTS5')")
        .fetch_one(&mut *conn)
        .await?;

    if fts5 != 1 {
        return Err(AppError::fatal(
            "migration.fts5",
            "FTS5 no está habilitado en esta build de SQLite; la búsqueda no puede funcionar",
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retain_last_n_no_toca_archivos_ajenos_a_migraciones(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::TempDir::new()?;
        for name in [
            "pre-migrate-1.db",
            "pre-migrate-2.db",
            "pre-migrate-3.db",
            "manual.db",
            "nota.txt",
        ] {
            std::fs::write(dir.path().join(name), b"x")?;
        }

        retain_last_n(dir.path(), 1);

        assert!(
            dir.path().join("manual.db").exists(),
            "un respaldo manual no debe purgarse"
        );
        assert!(dir.path().join("nota.txt").exists());
        let migraciones = std::fs::read_dir(dir.path())?
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("pre-migrate-")
            })
            .count();
        assert_eq!(migraciones, 1, "solo se conserva el backup más reciente");
        Ok(())
    }

    #[test]
    fn latest_backup_ignora_bases_que_no_son_de_migracion() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::TempDir::new()?;
        let db_path = dir.path().join("promptvault.db");
        let backups = dir.path().join("backups");
        std::fs::create_dir_all(&backups)?;
        std::fs::write(backups.join("manual.db"), b"x")?;

        assert_eq!(
            latest_backup(&db_path),
            None,
            "solo los backups pre-migrate son restaurables"
        );

        let migration = backups.join("pre-migrate-2026.db");
        std::fs::write(&migration, b"x")?;
        assert_eq!(latest_backup(&db_path), Some(migration));
        Ok(())
    }
}
