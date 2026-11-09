//! Pool de conexiones SQLite.
//!
//! D-17: la SQL vive detrás de los repositorios; acá solo se posee el pool.
//! Las PRAGMAs se aplican a CADA conexión nueva (gotcha: `foreign_keys` no
//! persiste entre conexiones; sin él, los `ON DELETE CASCADE` no se disparan).

use std::path::Path;

use sqlx::sqlite::{
    SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions, SqliteSynchronous,
};

use crate::repositories::StorageError;

/// Máximo de conexiones del pool. SQLite es de un solo escritor: valores altos
/// no aceleran escrituras, pero permiten lecturas solapadas en WAL.
const MAX_CONNECTIONS: u32 = 8;

/// Timeout para adquirir una conexión cuando todas están en uso.
const BUSY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

#[derive(Clone)]
pub struct Database {
    pool: SqlitePool,
}

impl Database {
    /// Nombre del archivo de base dentro del directorio de datos de la app.
    pub const FILENAME: &'static str = "promptvault.db";

    #[must_use]
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Abre una transacción de escritura con `BEGIN IMMEDIATE`.
    ///
    /// Una transacción diferida (`pool.begin()`) que primero lee y después
    /// escribe falla al instante con `SQLITE_BUSY_SNAPSHOT` en WAL si otro
    /// escritor confirmó entretanto: `busy_timeout` no aplica a ese caso. Tomar
    /// el lock de escritura al inicio hace que los escritores esperen su turno.
    ///
    /// # Errors
    /// [`sqlx::Error`] si no hay conexión o el lock no llega dentro del timeout.
    pub async fn begin_write(
        &self,
    ) -> Result<sqlx::Transaction<'static, sqlx::Sqlite>, sqlx::Error> {
        self.pool.begin_with("BEGIN IMMEDIATE").await
    }

    /// Abre (o crea) la base en `path` con las PRAGMAs del diseño (RNF-10).
    ///
    /// # Errors
    /// [`StorageError`] si el pool no se puede construir o conectar.
    pub async fn open(path: &Path) -> Result<Self, StorageError> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(BUSY_TIMEOUT);

        let pool = SqlitePoolOptions::new()
            .max_connections(MAX_CONNECTIONS)
            .connect_with(options)
            .await?;

        Ok(Self { pool })
    }
}
