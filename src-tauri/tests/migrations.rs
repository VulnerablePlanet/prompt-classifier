//! Tests de integración del migrador (D-20) sobre SQLite real en archivo.
//!
//! Cubren lo que el arranque necesita garantizar: que la 0003 repara árboles
//! de categorías ya guardados con el formato viejo, que un downgrade de la app
//! no arranca sobre un esquema desconocido, que una migración alterada se
//! detecta y que el backup previo es una base válida.

use promptvault_lib::infrastructure::clock::SystemClock;
use promptvault_lib::infrastructure::db::Database;
use promptvault_lib::infrastructure::migrator::{self, MigrationOutcome, MIGRATIONS};

/// Base temporal migrada solo hasta `version`, como la dejaría una versión
/// anterior de la app.
async fn base_en_version(version: i64) -> (Database, std::path::PathBuf, tempfile::TempDir) {
    let dir = tempfile::TempDir::new().expect("crear directorio temporal");
    let db_path = dir.path().join("test.db");
    let db = Database::open(&db_path).await.expect("abrir base temporal");

    sqlx::query(
        "CREATE TABLE schema_version (
            version INTEGER PRIMARY KEY, name TEXT NOT NULL,
            checksum TEXT NOT NULL, applied_at TEXT NOT NULL)",
    )
    .execute(db.pool())
    .await
    .expect("crear schema_version");

    for migration in MIGRATIONS.iter().filter(|m| m.version <= version) {
        sqlx::raw_sql(migration.sql)
            .execute(db.pool())
            .await
            .expect("aplicar migración previa");
        sqlx::query("INSERT INTO schema_version VALUES (?1, ?2, ?3, '2026-01-01T00:00:00Z')")
            .bind(migration.version)
            .bind(migration.name)
            .bind(migration.checksum)
            .execute(db.pool())
            .await
            .expect("registrar migración previa");
    }

    (db, db_path, dir)
}

async fn insertar_categoria(db: &Database, id: i64, parent: Option<i64>, name: &str, path: &str) {
    sqlx::query(
        "INSERT INTO category (id, uuid, parent_id, name, slug, path, sort_order, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?4, ?5, 0, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .bind(id)
    .bind(format!("uuid-{id}"))
    .bind(parent)
    .bind(name)
    .bind(path)
    .execute(db.pool())
    .await
    .expect("insertar categoría legada");
}

#[tokio::test]
async fn la_0003_reconstruye_paths_y_desduplica_raices() {
    let (db, db_path, _dir) = base_en_version(2).await;

    // Formato viejo: toda raíz con path '/', hijos sin el id de su raíz, y dos
    // raíces que solo difieren en capitalización (RN-10 no se aplicaba).
    insertar_categoria(&db, 1, None, "Escritura", "/").await;
    insertar_categoria(&db, 2, None, "Código", "/").await;
    insertar_categoria(&db, 3, Some(1), "General", "/3/").await;
    insertar_categoria(&db, 4, Some(2), "General", "/4/").await;
    insertar_categoria(&db, 5, Some(3), "Emails", "/3/5/").await;
    insertar_categoria(&db, 6, None, "escritura", "/").await;

    let outcome = migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect("migrar a la última versión");
    assert!(matches!(
        outcome,
        MigrationOutcome::Migrated { from: 2, .. }
    ));

    let filas: Vec<(i64, String, String)> =
        sqlx::query_as("SELECT id, name, path FROM category ORDER BY path")
            .fetch_all(db.pool())
            .await
            .expect("leer categorías");

    assert_eq!(
        filas,
        vec![
            (1, "Escritura".to_string(), "/1/".to_string()),
            (3, "General".to_string(), "/1/3/".to_string()),
            (5, "Emails".to_string(), "/1/3/5/".to_string()),
            (2, "Código".to_string(), "/2/".to_string()),
            (4, "General".to_string(), "/2/4/".to_string()),
            (6, "escritura (6)".to_string(), "/6/".to_string()),
        ],
        "orden jerárquico por path y la raíz duplicada renombrada"
    );

    // El índice parcial ya impide nuevas raíces duplicadas a nivel de base.
    let duplicada = sqlx::query(
        "INSERT INTO category (uuid, parent_id, name, slug, path, created_at, updated_at)
         VALUES ('x', NULL, 'ESCRITURA', 'escritura', '/', 'x', 'x')",
    )
    .execute(db.pool())
    .await;
    assert!(
        duplicada.is_err(),
        "la base debe rechazar raíces duplicadas"
    );
}

#[tokio::test]
async fn una_base_de_una_version_mas_nueva_no_arranca() {
    let (db, db_path, _dir) = base_en_version(i64::MAX).await;
    sqlx::query("INSERT INTO schema_version VALUES (9999, 'futura', 'x', 'x')")
        .execute(db.pool())
        .await
        .expect("simular migración futura");

    let error = migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect_err("un downgrade debe abortar el arranque");
    assert_eq!(error.code, "migration.newer_schema");
}

#[tokio::test]
async fn una_migracion_alterada_se_detecta() {
    let (db, db_path, _dir) = base_en_version(i64::MAX).await;
    sqlx::query("UPDATE schema_version SET checksum = 'alterado' WHERE version = 1")
        .execute(db.pool())
        .await
        .expect("alterar checksum");

    let error = migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect_err("el checksum alterado debe abortar el arranque");
    assert_eq!(error.code, "migration.checksum_mismatch");
}

#[tokio::test]
async fn el_backup_previo_es_una_base_valida_con_los_datos() {
    let (db, db_path, _dir) = base_en_version(2).await;
    insertar_categoria(&db, 1, None, "Escritura", "/").await;

    migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect("migrar");

    let backups: Vec<std::path::PathBuf> = std::fs::read_dir(db_path.with_file_name("backups"))
        .expect("leer directorio de backups")
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();
    assert_eq!(backups.len(), 1, "un backup por arranque con migraciones");

    let copia = Database::open(backups.first().expect("backup"))
        .await
        .expect("abrir backup");
    let (version, path): (i64, String) = sqlx::query_as(
        "SELECT (SELECT MAX(version) FROM schema_version), path FROM category WHERE id = 1",
    )
    .fetch_one(copia.pool())
    .await
    .expect("leer backup");
    assert_eq!(version, 2, "el backup es el estado ANTERIOR a migrar");
    assert_eq!(path, "/");
}

#[tokio::test]
async fn detecta_invariante_rota_incluso_sin_migraciones_pendientes() {
    let (db, db_path, _dir) = base_en_version(i64::MAX).await;

    sqlx::query("DROP TABLE prompt_fts")
        .execute(db.pool())
        .await
        .expect("simular pérdida de tabla FTS");

    let error = migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect_err("debe detectar la tabla faltante aunque no haya migraciones pendientes");
    assert_eq!(error.code, "migration.invariant");
}

#[tokio::test]
async fn la_primera_instalacion_no_crea_un_backup_vacio() {
    let dir = tempfile::TempDir::new().expect("crear directorio temporal");
    let db_path = dir.path().join("test.db");
    let db = Database::open(&db_path).await.expect("abrir base nueva");

    let outcome = migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect("migrar base nueva");
    assert!(matches!(
        outcome,
        MigrationOutcome::Migrated { from: 0, .. }
    ));

    let backups_dir = db_path.with_file_name("backups");
    let backups = std::fs::read_dir(&backups_dir).map_or(0, |entries| entries.count());
    assert_eq!(
        backups, 0,
        "una base nueva no tiene datos que respaldar antes de migrar"
    );
}

#[tokio::test]
async fn restore_latest_backup_recupera_una_base_corrupta() {
    let (db, db_path, _dir) = base_en_version(2).await;
    insertar_categoria(&db, 1, None, "Escritura", "/").await;

    migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect("migrar y generar backup");

    // Simular corrupción de checksum tras el arranque.
    sqlx::query("UPDATE schema_version SET checksum = 'roto' WHERE version = 1")
        .execute(db.pool())
        .await
        .expect("alterar checksum");
    db.pool().close().await;
    drop(db);

    let restored = migrator::restore_latest_backup(&db_path).expect("restaurar backup");
    assert!(restored, "debe encontrar y restaurar el backup previo");

    let db_restaurada = Database::open(&db_path).await.expect("reabrir base");
    let outcome = migrator::ensure_schema(db_restaurada.pool(), &db_path, &SystemClock)
        .await
        .expect("re-migrar sobre el respaldo limpio");
    assert!(matches!(
        outcome,
        MigrationOutcome::Migrated { from: 2, .. }
    ));
}
