//! Verificación del spike R-01: FTS5 habilitado en el SQLite embebido.
//!
//! Ejecutar con `cargo test --test fts5_check --release`.
//! Si este test falla en Android, la build de SQLite de `sqlx` no incluye FTS5
//! y hay que caer al fallback documentado en el README.
//!
//! La app abre la base con `sqlx` directamente (D-17), sin plugin SQL: lo que
//! este test verifica es la build de SQLite que trae `sqlx`, no la del plugin.

use sqlx::sqlite::SqlitePoolOptions;

#[tokio::test]
async fn fts5_disponible_en_sqlite_embebido() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .expect("abrir sqlite en memoria");

    sqlx::query("CREATE VIRTUAL TABLE probe USING fts5(text)")
        .execute(&pool)
        .await
        .expect("crear tabla FTS5");

    sqlx::query("INSERT INTO probe(text) VALUES ('prompt de prueba')")
        .execute(&pool)
        .await
        .expect("insertar fila");

    let (rowid,): (i64,) = sqlx::query_as("SELECT rowid FROM probe WHERE probe MATCH 'prueba'")
        .fetch_one(&pool)
        .await
        .expect("consultar por FTS5");

    assert_eq!(rowid, 1, "FTS5 debe devolver la fila insertada");
}
