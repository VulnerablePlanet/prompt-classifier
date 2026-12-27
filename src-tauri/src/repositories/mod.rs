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
    /// El payload de sincronización no se pudo serializar a JSON.
    #[error("no se pudo serializar el payload de sincronización: {0}")]
    SyncPayload(#[from] serde_json::Error),
}

/// Registro para crear la fila `prompt` (denormalización de la versión current).
pub struct NewPromptRecord {
    pub uuid: String,
    /// ULID estable que viaja al servidor (D-42).
    pub sync_id: String,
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
    /// ULID estable de la versión inmutable (D-42).
    pub sync_id: String,
    pub version_number: i64,
    pub title: String,
    pub body: String,
    pub body_size: i64,
    pub token_estimate: i64,
    pub change_kind: &'static str,
    pub editor_note: Option<String>,
    pub created_at: String,
}

/// Snapshot de fila `prompt` leído dentro de una transacción de escritura.
#[derive(Debug, Clone)]
pub struct PromptRowRecord {
    pub id: i64,
    pub uuid: String,
    pub sync_id: String,
    /// Revisión local monótona (D-42).
    pub rev: i64,
    pub category_id: Option<i64>,
    pub current_version_number: i64,
    pub title: String,
    pub status: String,
    pub is_favorite: bool,
    pub use_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

/// Versión histórica leída de `prompt_version`.
#[derive(Debug, Clone)]
pub struct VersionRecord {
    pub version_number: i64,
    pub title: String,
    pub body: String,
    pub body_size: i64,
    pub token_estimate: i64,
    pub change_kind: String,
    pub editor_note: Option<String>,
    pub created_at: String,
}

/// Detalle completo leído por [`PromptReaderRepo`].
#[derive(Debug, Clone)]
pub struct PromptDetailRecord {
    pub id: i64,
    pub uuid: String,
    pub category_id: Option<i64>,
    pub current_version_number: i64,
    pub title: String,
    pub body: String,
    pub status: String,
    pub is_favorite: bool,
    pub use_count: i64,
    pub last_used_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub tags: Vec<String>,
    pub versions: Vec<VersionRecord>,
}

/// Filtros de listado sin búsqueda FTS.
#[derive(Debug, Clone)]
pub struct PromptListFilter {
    pub category_path_prefix: Option<String>,
    pub favorites_only: bool,
    pub trashed_only: bool,
    pub limit: i64,
    pub offset: i64,
}

/// Campos mutables al editar o restaurar una versión de un prompt.
pub struct UpdatePromptRecord<'a> {
    pub prompt_id: i64,
    pub title: &'a str,
    pub preview: &'a str,
    pub category_id: Option<i64>,
    pub current_version_number: i64,
    pub updated_at: &'a str,
}

/// Cambio de estado (`active` / `trashed`) sobre un prompt existente.
pub struct PromptStatusUpdate<'a> {
    pub prompt_id: i64,
    pub status: &'a str,
    pub trashed_at: Option<&'a str>,
    pub updated_at: &'a str,
}

/// Evento de uso idempotente (RN-12).
pub struct UsageEventRecord<'a> {
    pub prompt_id: i64,
    pub client_event_id: &'a str,
    pub kind: &'a str,
    pub occurred_at: &'a str,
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

    /// Lee la fila `prompt` dentro de una transacción de escritura.
    ///
    /// # Errors
    /// [`StorageError`] si la lectura falla.
    async fn find_prompt(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
    ) -> Result<Option<PromptRowRecord>, StorageError>;

    /// Actualiza título, preview, categoría, versión actual y timestamp.
    ///
    /// # Errors
    /// [`StorageError`] si la actualización falla.
    async fn update_prompt(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        record: &UpdatePromptRecord<'_>,
    ) -> Result<(), StorageError>;

    /// Alterna el indicador de favorito y devuelve el estado resultante.
    ///
    /// # Errors
    /// [`StorageError`] si la actualización falla.
    async fn toggle_favorite(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
        now: &str,
    ) -> Result<Option<PromptRowRecord>, StorageError>;

    /// Cambia el estado (`active` / `trashed`) del prompt.
    ///
    /// # Errors
    /// [`StorageError`] si la actualización falla.
    async fn set_status(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        update: &PromptStatusUpdate<'_>,
    ) -> Result<Option<PromptRowRecord>, StorageError>;

    /// Elimina definitivamente el prompt (cascade sobre versiones, tags y eventos).
    ///
    /// # Errors
    /// [`StorageError`] si la eliminación falla.
    async fn delete_prompt(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
    ) -> Result<bool, StorageError>;

    /// Registra un evento de uso idempotente por `client_event_id` e incrementa `use_count` si aplica.
    ///
    /// # Errors
    /// [`StorageError`] si la escritura falla.
    async fn record_usage(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        event: &UsageEventRecord<'_>,
    ) -> Result<Option<PromptRowRecord>, StorageError>;
}

/// Lectura de prompts para listas y vista de detalle (CU-03 / RF-01 / RF-06).
#[async_trait]
pub trait PromptReaderRepo: Send + Sync {
    /// Lista prompts filtrados por estado, favoritos o subárbol de categoría.
    ///
    /// # Errors
    /// [`StorageError`] si la consulta falla.
    async fn list_prompts(
        &self,
        pool: &SqlitePool,
        filter: &PromptListFilter,
    ) -> Result<Vec<SearchHit>, StorageError>;

    /// Obtiene el detalle completo de un prompt con su cuerpo actual, tags y versiones.
    ///
    /// # Errors
    /// [`StorageError`] si la consulta falla.
    async fn get_prompt_detail(
        &self,
        pool: &SqlitePool,
        prompt_id: i64,
    ) -> Result<Option<PromptDetailRecord>, StorageError>;
}

/// Escritura y lectura de la cadena de versiones (RF-06).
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

    /// Obtiene una versión específica de un prompt.
    ///
    /// # Errors
    /// [`StorageError`] si la lectura falla.
    async fn find_version(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
        version_number: i64,
    ) -> Result<Option<VersionRecord>, StorageError>;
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

    /// Reemplaza la entrada del índice `FTS5` para un prompt editado o restaurado.
    ///
    /// # Errors
    /// [`StorageError`] si la actualización falla.
    async fn reindex_prompt(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        record: FtsRecord<'_>,
    ) -> Result<(), StorageError>;

    /// Elimina un prompt del índice `FTS5`.
    ///
    /// # Errors
    /// [`StorageError`] si el borrado falla.
    async fn delete_prompt(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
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
    /// ULID estable que viaja al servidor (D-42).
    pub sync_id: String,
    pub name: String,
    pub slug: String,
    pub created_at: String,
}

/// Resultado de resolver un nombre de tag a su fila.
#[derive(Debug, Clone)]
pub struct ResolvedTag {
    pub id: i64,
    /// ULID estable que viaja al servidor (D-42).
    pub sync_id: String,
    /// Revisión local vigente tras la resolución.
    pub rev: i64,
    /// Nombre canónico leído de la fila: puede diferir en capitalización del
    /// de entrada porque `tag.name` es `COLLATE NOCASE` (RN-09).
    pub name: String,
    pub slug: String,
    pub created_at: String,
    pub updated_at: String,
    /// `true` si la fila se acabó de crear en esta resolución.
    pub created_now: bool,
    /// `true` si la fila estaba en papelera y se reactivó (RN-09).
    pub reactivated: bool,
}

impl ResolvedTag {
    /// `true` si la resolución cambió la fila y hay que encolar su sync.
    #[must_use]
    pub fn needs_sync(&self) -> bool {
        self.created_now || self.reactivated
    }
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

    /// Asigna un conjunto de tags a un prompt e incrementa `usage_count` (D-34).
    ///
    /// Devuelve los enlaces efectivamente presentes, con su `sync_id`, para
    /// que el servicio encole las operaciones de sync (D-42).
    ///
    /// # Errors
    /// [`StorageError`] si la escritura falla.
    async fn attach_tags(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
        tag_ids: &[i64],
        now: &str,
    ) -> Result<Vec<PromptTagLink>, StorageError>;

    /// Reemplaza los tags de un prompt y ajusta `usage_count` de forma consistente.
    ///
    /// Devuelve los enlaces añadidos y retirados para encolar su sync (D-42).
    ///
    /// # Errors
    /// [`StorageError`] si la escritura falla.
    async fn replace_prompt_tags(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
        new_tag_ids: &[i64],
        now: &str,
    ) -> Result<TagSyncChanges, StorageError>;

    /// Decrementa `usage_count` de todos los tags asociados a un prompt antes de borrarlo.
    ///
    /// # Errors
    /// [`StorageError`] si la actualización falla.
    async fn decrement_usage_for_prompt(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        prompt_id: i64,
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
    /// ULID estable que viaja al servidor (D-42).
    pub sync_id: String,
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
    /// ULID estable que viaja al servidor (D-42).
    pub sync_id: String,
    /// Revisión local monótona (D-42).
    pub rev: i64,
    pub name: String,
    pub slug: String,
    pub parent_id: Option<i64>,
    pub path: String,
    pub sort_order: i64,
    pub created_at: String,
    pub updated_at: String,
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

// ── RELACIONES PROMPT ↔ TAG SINCRONIZABLES (D-42) ─────────────────────────

/// Enlace `prompt_tag` con su identidad global, para encolar su sync.
#[derive(Debug, Clone)]
pub struct PromptTagLink {
    pub sync_id: String,
    pub rev: i64,
    pub prompt_id: i64,
    pub tag_id: i64,
    pub tag_sync_id: String,
    pub assigned_at: String,
}

/// Cambios de relaciones al reemplazar los tags de un prompt.
#[derive(Debug, Clone, Default)]
pub struct TagSyncChanges {
    pub added: Vec<PromptTagLink>,
    pub removed: Vec<PromptTagLink>,
}

// ── OUTBOX LOCAL (D-42.2) ─────────────────────────────────────────────────

/// Operación nueva a encolar dentro de la transacción del caso de uso.
pub struct NewOutboxOp<'a> {
    /// ULID idempotente generado por el servicio.
    pub op_id: &'a str,
    /// Valor de [`crate::domain::sync::SyncEntityType::as_db`].
    pub entity_type: &'a str,
    pub entity_sync_id: &'a str,
    pub rev: i64,
    pub deleted_at: Option<&'a str>,
    /// Snapshot JSON de la entidad (sin secretos).
    pub payload: &'a str,
    pub created_at: &'a str,
}

/// Operación leída del outbox para el futuro cliente HTTP (Fase 3).
#[derive(Debug, Clone)]
pub struct OutboxOp {
    pub op_id: String,
    pub entity_type: String,
    pub entity_sync_id: String,
    pub rev: i64,
    pub deleted_at: Option<String>,
    pub payload: String,
    pub state: String,
    pub attempt_count: i64,
    pub last_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Cola local de cambios pendientes de enviar (D-42.2).
#[async_trait]
pub trait OutboxRepo: Send + Sync {
    /// Encola una operación. Se llama SIEMPRE dentro de la transacción del
    /// caso de uso (D-14): si el commit falla, la operación desaparece con él.
    ///
    /// # Errors
    /// [`StorageError`] si la inserción falla.
    async fn enqueue(
        &self,
        transaction: &mut Transaction<'_, Sqlite>,
        op: &NewOutboxOp<'_>,
    ) -> Result<(), StorageError>;

    /// Lista operaciones pendientes o fallidas, de la más antigua a la nueva.
    ///
    /// # Errors
    /// [`StorageError`] si la consulta falla.
    async fn list_pending(
        &self,
        pool: &SqlitePool,
        limit: i64,
    ) -> Result<Vec<OutboxOp>, StorageError>;

    /// Lista operaciones enviables (pendientes o fallidas por error recuperable),
    /// excluyendo las marcadas con conflicto de dominio que requieren resolución
    /// manual. Se usa para construir lotes de push sin reintentar conflictos.
    ///
    /// # Errors
    /// [`StorageError`] si la consulta falla.
    async fn list_pushable(
        &self,
        pool: &SqlitePool,
        limit: i64,
    ) -> Result<Vec<OutboxOp>, StorageError>;

    /// Lista las operaciones fallidas por conflicto de dominio con su detalle
    /// para exponerlas a la UI sin payloads.
    ///
    /// # Errors
    /// [`StorageError`] si la consulta falla.
    async fn list_conflicts(&self, pool: &SqlitePool) -> Result<Vec<OutboxOp>, StorageError>;

    /// Marca operaciones como sincronizadas; devuelve cuántas cambiaron.
    ///
    /// # Errors
    /// [`StorageError`] si la actualización falla.
    async fn mark_synced(
        &self,
        pool: &SqlitePool,
        op_ids: &[String],
        now: &str,
    ) -> Result<u64, StorageError>;

    /// Marca una operación como fallida e incrementa su contador de intentos.
    ///
    /// # Errors
    /// [`StorageError`] si la actualización falla.
    async fn mark_failed(
        &self,
        pool: &SqlitePool,
        op_id: &str,
        error: &str,
        now: &str,
    ) -> Result<bool, StorageError>;

    /// Lista los `entity_sync_id` de operaciones fallidas por conflicto de
    /// dominio (`last_error` empieza con `conflict:`). El pull los excluye para
    /// no pisar datos locales en conflicto sin resolución manual (D-42).
    ///
    /// # Errors
    /// [`StorageError`] si la consulta falla.
    async fn list_conflict_sync_ids(&self, pool: &SqlitePool) -> Result<Vec<String>, StorageError>;

    /// Cuenta operaciones pendientes o fallidas.
    ///
    /// # Errors
    /// [`StorageError`] si la consulta falla.
    async fn count_pending(&self, pool: &SqlitePool) -> Result<i64, StorageError>;
}

// ── ESTADO DE SINCRONIZACIÓN (D-42.3) ─────────────────────────────────────

/// Fila única de `sync_state`.
#[derive(Debug, Clone)]
pub struct SyncStateRecord {
    pub device_id: String,
    pub cursor: Option<String>,
    pub last_sync_at: Option<String>,
    pub last_error: Option<String>,
}

/// Estado persistido del cursor y del dispositivo (D-42.3).
#[async_trait]
pub trait SyncStateRepo: Send + Sync {
    /// Lee la fila única; `None` si la migración no la creó.
    ///
    /// # Errors
    /// [`StorageError`] si la consulta falla.
    async fn get(&self, pool: &SqlitePool) -> Result<Option<SyncStateRecord>, StorageError>;

    /// Avanza el cursor tras un pull exitoso y limpia el último error.
    ///
    /// # Errors
    /// [`StorageError`] si la actualización falla.
    async fn update_cursor(
        &self,
        pool: &SqlitePool,
        cursor: Option<&str>,
        synced_at: &str,
    ) -> Result<(), StorageError>;

    /// Registra o limpia el último error de sincronización.
    ///
    /// # Errors
    /// [`StorageError`] si la actualización falla.
    async fn set_error(&self, pool: &SqlitePool, error: Option<&str>) -> Result<(), StorageError>;
}

// ── APLICACIÓN DE CAMBIOS REMOTOS (D-42, Fase 3) ──────────────────────────

/// Cambio remoto ya normalizado para aplicarlo a SQLite. El `rev` de la
/// entidad viaja en el payload cuando el contrato lo incluye; el servidor ya
/// resolvió LWW y esta capa aplica el estado ganador sin retroceder tombstones
/// locales en conflicto (esos `sync_id` llegan en `excluded`).
#[derive(Debug, Clone)]
pub struct RemoteSyncChange {
    pub entity_type: crate::domain::sync::SyncEntityType,
    pub sync_id: String,
    pub server_rev: i64,
    pub deleted_at: Option<String>,
    pub payload: serde_json::Value,
}

/// Resultado de aplicar un lote de cambios remotos.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncApplyReport {
    pub applied: i64,
    pub skipped: i64,
}

/// Entrada de una aplicación de página de pull: cambios, `sync_id` excluidos
/// por conflicto local, cursor nuevo y marca temporal de aplicación.
#[derive(Debug, Clone, Copy)]
pub struct SyncApplyBatch<'a> {
    pub changes: &'a [RemoteSyncChange],
    pub excluded: &'a [String],
    pub cursor: &'a str,
    pub applied_at: &'a str,
}

/// Aplicación atómica de páginas de pull sobre las tablas locales (D-42).
#[async_trait]
pub trait SyncApplyRepo: Send + Sync {
    /// Aplica los cambios, reconstruye derivados (paths, uso de tags, FTS) y
    /// guarda el cursor final en la MISMA transacción. Los `sync_id` en
    /// `excluded` se omiten para preservar datos locales en conflicto.
    ///
    /// # Errors
    /// [`StorageError`] si la transacción o alguna escritura falla.
    async fn apply_batch(
        &self,
        pool: &SqlitePool,
        batch: SyncApplyBatch<'_>,
    ) -> Result<SyncApplyReport, StorageError>;
}
