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
    /// Invariante rota: un tag recién insertado no se puede leer.
    #[error("el tag '{0}' no aparece en la base tras insertarlo")]
    TagMissing(String),
}

/// Registro para crear la fila `prompt` (denormalización de la versión current).
pub struct NewPromptRecord {
    pub uuid: String,
    pub title: String,
    /// Cuerpo acotado para listas (D-11).
    pub preview: String,
    /// Categoria asignada (RF-03). None = sin categoria.
    pub category_id: Option<i64>,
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
    /// Resumen crudo devuelto por `snippet()`, con las coincidencias marcadas
    /// por [`crate::domain::excerpt::MATCH_BEGIN`]/`MATCH_END`.
    ///
    /// Sigue siendo una `String` porque el formato de marcado es un detalle del
    /// SQL: lo interpreta [`crate::domain::excerpt::to_segments`] en la capa de
    /// servicios, no el repositorio.
    pub excerpt: String,
    pub is_favorite: bool,
    pub use_count: i64,
    pub updated_at: String,
}

// ── VOCABULARIO DE TAGS (RF-04, RN-02, RN-09) ─────────────────────────────

/// Registro para crear una fila `tag`.
pub struct NewTagRecord {
    pub uuid: String,
    pub name: String,
    pub slug: String,
    pub created_at: String,
}

/// Resultado de resolver un nombre de tag a su fila.
#[derive(Debug, Clone)]
pub struct ResolvedTag {
    pub id: i64,
    /// Nombre canónico leído de la fila: puede diferir en capitalización del
    /// de entrada porque `tag.name` es `COLLATE NOCASE` (RN-09).
    pub name: String,
    pub slug: String,
    /// `true` si la fila se acabó de crear en esta resolución.
    pub created_now: bool,
}

/// Lectura de una fila `tag` para la UI.
#[derive(Debug, Clone)]
pub struct TagRecord {
    pub id: i64,
    pub uuid: String,
    pub name: String,
    pub slug: String,
    pub color: Option<String>,
    pub usage_count: i64,
    pub status: String,
}

/// Escritura y lectura del vocabulario de tags (RF-04).
#[async_trait]
pub trait TagRepo: Send + Sync {
    /// Resuelve una lista de nombres a ids, creando las filas que falten.
    /// Todo dentro de la transacción del servicio (D-33).
    ///
    /// # Errors
    /// [`StorageError`] si alguna consulta o inserción falla.
    async fn resolve_tags(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        names: &[String],
        now: &str,
    ) -> Result<Vec<ResolvedTag>, StorageError>;

    /// Incrementa `usage_count` de los tags dados (D-34).
    ///
    /// # Errors
    /// [`StorageError`] si la actualización falla.
    async fn bump_usage(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        tag_ids: &[i64],
    ) -> Result<(), StorageError>;

    /// Lista las tags activas, las más usadas primero (D-34).
    ///
    /// # Errors
    /// [`StorageError`] si la consulta falla.
    async fn list_tags(&self, pool: &SqlitePool) -> Result<Vec<TagRecord>, StorageError>;
}

// ── ÁRBOL DE CATEGORÍAS (RF-03, RN-10, RN-15) ─────────────────────────────

/// Registro para crear una fila `category`.
pub struct NewCategoryRecord {
    pub uuid: String,
    pub name: String,
    pub slug: String,
    pub parent_id: Option<i64>,
    /// Ruta materializada ya calculada con [`crate::domain::category::child_path`].
    pub path: String,
    pub sort_order: i64,
    pub created_at: String,
}

/// Lectura de una fila `category` para la UI.
#[derive(Debug, Clone)]
pub struct CategoryRecord {
    pub id: i64,
    pub uuid: String,
    pub name: String,
    pub parent_id: Option<i64>,
    pub path: String,
    pub sort_order: i64,
}

/// Escritura y lectura del árbol de categorías (RF-03).
#[async_trait]
pub trait CategoryRepo: Send + Sync {
    /// Inserta una categoría y devuelve su id. La unicidad (RN-10) y la regla de
    /// ciclo (RN-15) se validan en el servicio antes de llamar.
    ///
    /// # Errors
    /// [`StorageError`] si la inserción falla.
    async fn create_category(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        record: &NewCategoryRecord,
    ) -> Result<i64, StorageError>;

    /// Actualiza el `path` de una categoría. Sirve para cerrar el ciclo del
    /// camino materializado: el `path` incluye el propio id, que recién se
    /// conoce después del `INSERT`.
    ///
    /// `now` lo pasa el servicio desde su `Clock` inyectado (D-21): el
    /// repositorio no puede leer el reloj del sistema por su cuenta, porque
    /// eso haría no determinista el `updated_at` en los tests.
    ///
    /// # Errors
    /// [`StorageError`] si la actualización falla.
    async fn update_path(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        id: i64,
        path: &str,
        now: &str,
    ) -> Result<(), StorageError>;

    /// Lista el árbol completo ordenado por `path` (orden jerárquico natural).
    ///
    /// # Errors
    /// [`StorageError`] si la consulta falla.
    async fn list_categories(&self, pool: &SqlitePool)
        -> Result<Vec<CategoryRecord>, StorageError>;

    /// Busca una categoría por nombre dentro de un padre. Sirve para validar
    /// RN-10 (unicidad hermano) antes de insertar.
    ///
    /// # Errors
    /// [`StorageError`] si la consulta falla.
    async fn find_by_name(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        parent_id: Option<i64>,
        name: &str,
    ) -> Result<Option<i64>, StorageError>;

    /// Busca una categoría por id. Sirve para validar que una asignación del
    /// `PromptWriter` apunta a una fila existente y para leer su nombre.
    ///
    /// # Errors
    /// [`StorageError`] si la consulta falla.
    async fn find_by_id(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        id: i64,
    ) -> Result<Option<CategoryRecord>, StorageError>;
}
