//! Puertos de persistencia (D-17, `ISP`).
//!
//! Los servicios dependen de estos traits, nunca de `sqlx` directo. Esto es el
//! punto de swap para `SQLCipher` y sync (RNF-11), y lo que permite fakes en tests.

pub mod sqlite;

use async_trait::async_trait;
use sqlx::{Sqlite, SqlitePool, Transaction};

/// Error de infraestructura. Los detalles no se filtran crudos a la frontera IPC.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error(transparent)]
    Sqlx(#[from] sqlx::Error),
    #[error("no existe la versión {version} del prompt {prompt_id}")]
    VersionNotFound { prompt_id: i64, version: i64 },
    #[error("índice FTS inconsistente para el prompt {0}")]
    FtsDrift(i64),
}

/// Registro para crear la fila `prompt` (denormalización de la versión current).
pub struct NewPromptRecord {
    pub uuid: String,
    pub title: String,
    /// Cuerpo acotado para listas (D-11).
    pub preview: String,
    pub created_at: String,
}

/// Registro para insertar una versión inmutable (RN-04).
pub struct NewVersionRecord {
    pub prompt_id: i64,
    pub version_number: i64,
    pub title: String,
    pub body: String,
    pub body_size: i64,
    pub token_estimate: i64,
    pub change_kind: &'static str,
    pub created_at: String,
}

/// Escritura de la identidad del prompt (RF-01).
#[async_trait]
pub trait PromptWriterRepo: Send + Sync {
    /// Inserta la fila `prompt` y devuelve su id. Dentro de la transacción del servicio.
    ///
    /// # Errors
    /// [`StorageError`] si la inserción falla.
    async fn create_prompt(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        record: &NewPromptRecord,
    ) -> Result<i64, StorageError>;
}

/// Escritura de la cadena de versiones (RF-06).
#[async_trait]
pub trait VersionRepo: Send + Sync {
    /// Inserta una versión. Inmutable: jamás se actualiza ni se borra (RN-04).
    ///
    /// # Errors
    /// [`StorageError`] si la inserción falla.
    async fn insert_version(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        record: &NewVersionRecord,
    ) -> Result<(), StorageError>;
}

/// Campos denormalizados que alimentan el índice `FTS5` (D-09).
#[derive(Debug, Clone, Copy)]
pub struct FtsRecord<'a> {
    pub prompt_id: i64,
    pub title: &'a str,
    pub body: &'a str,
    pub tags: &'a str,
    pub category: &'a str,
}

/// Indexación de texto completo (RF-09, D-09).
#[async_trait]
pub trait FtsIndex: Send + Sync {
    /// Indexa un prompt recién creado (no requiere borrado previo).
    ///
    /// # Errors
    /// [`StorageError`] si la indexación falla.
    async fn index_new_prompt(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        record: FtsRecord<'_>,
    ) -> Result<(), StorageError>;
}

/// Lectura del índice de búsqueda (RF-09).
#[async_trait]
pub trait SearchRepo: Send + Sync {
    /// Ejecuta un patrón MATCH ya sanitizado con ranking bm25 y resaltado.
    ///
    /// # Errors
    /// [`StorageError`] si la consulta falla.
    async fn search(
        &self,
        pool: &SqlitePool,
        pattern: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<SearchHit>, StorageError>;
}

/// Resultado de lectura para la lista de búsqueda.
#[derive(Debug, Clone)]
pub struct SearchHit {
    pub id: i64,
    pub title: String,
    pub excerpt: String,
    pub is_favorite: bool,
    pub use_count: i64,
    pub updated_at: String,
}
