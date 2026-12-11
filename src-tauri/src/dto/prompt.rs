//! DTOs del contrato IPC (D-16/D-18).
//!
//! Reglas:
//! - `camelCase` en la frontera (JS-idiomático); los comandos son `snake_case`.
//! - Los tipos internos del dominio NUNCA se exponen directo: se mapean aca.
//! - Los enteros de SQLite que pueden superar 2^53 (ids, contadores, versiones,
//!   paginacion) cruzan como [`IdString`]: Specta prohibe i64/usize para evitar
//!   perdida de precision en JS, y ademas deja la puerta abierta al `uuid`
//!   textual de futuro (D-07).

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::domain::excerpt::TextSegment;
use crate::domain::prompt::{Prompt, PromptStatus};

/// Identificador o contador en la frontera IPC: siempre texto.
///
/// Serializa/deserializa como un string plano (`#[serde(transparent)]`), de
/// modo que en TypeScript es `string` y no hay conversiones manuales.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(transparent)]
pub struct IdString(pub String);

impl From<i64> for IdString {
    fn from(value: i64) -> Self {
        Self(value.to_string())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CaptureSource {
    /// Formulario dentro de la app.
    Editor,
    /// Atajo global de escritorio.
    Hotkey,
    /// Share-sheet de Android (v1.1).
    ShareSheet,
    /// Importacion masiva.
    Import,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CreatePromptInput {
    /// Si es None o vacio, se deriva del cuerpo.
    pub title: Option<String>,
    pub body: String,
    /// Nombres de etiquetas; la capa de servicios resuelve el vocabulario.
    pub tags: Vec<String>,
    /// Id de la categoria asignada (RF-03). Opcional: un prompt puede no tenerla.
    pub category_id: Option<IdString>,
    pub source: CaptureSource,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptDto {
    pub id: IdString,
    pub uuid: String,
    pub title: String,
    /// Numero de version actual (RN-03).
    pub current_version_number: IdString,
    pub status: String,
    pub is_favorite: bool,
    /// Contador de usos (RN-12).
    pub use_count: IdString,
    pub created_at: String,
    pub updated_at: String,
}

impl From<Prompt> for PromptDto {
    fn from(prompt: Prompt) -> Self {
        Self {
            id: prompt.id.into(),
            uuid: prompt.uuid,
            title: prompt.title,
            current_version_number: prompt.current_version_number.into(),
            status: match prompt.status {
                PromptStatus::Active => "active",
                PromptStatus::Trashed => "trashed",
            }
            .to_string(),
            is_favorite: prompt.is_favorite,
            use_count: prompt.use_count.into(),
            created_at: prompt.created_at,
            updated_at: prompt.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SearchQuery {
    pub text: Option<String>,
    /// Numero de resultados a devolver (paginacion).
    pub limit: Option<IdString>,
    /// Desplazamiento para paginar.
    pub offset: Option<IdString>,
}

/// Fragmento plano del excerpt, con su condición de coincidencia.
///
/// Viaja como `text` + `matched`, **nunca** como marcado HTML. Antes el excerpt
/// venía como `String` con `<mark>` incrustado y el frontend lo pintaba con
/// `{@html}`, lo que hacía que el cuerpo del prompt —texto del usuario, sin
/// sanear— se ejecutara como HTML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExcerptSegment {
    /// Texto plano: puede contener `<`, `&` o `<script>` y llega intacto. El
    /// consumidor debe renderizarlo escapando.
    pub text: String,
    /// `true` si el fragmento cae dentro de una coincidencia de la búsqueda.
    pub matched: bool,
}

impl From<TextSegment> for ExcerptSegment {
    fn from(segment: TextSegment) -> Self {
        Self {
            text: segment.text,
            matched: segment.matched,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SearchHitDto {
    pub id: IdString,
    pub title: String,
    /// Resumen del prompt partido en fragmentos, con la coincidencia marcada
    /// (D-09). Segmentos en vez de HTML: el frontend marca con `<mark>` sobre
    /// texto escapado por Svelte y no necesita `{@html}` en ningún punto.
    pub excerpt: Vec<ExcerptSegment>,
    pub is_favorite: bool,
    /// Contador de usos (RN-12).
    pub use_count: IdString,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SearchResultDto {
    pub items: Vec<SearchHitDto>,
    pub has_more: bool,
}

/// Consulta para listar prompts sin texto de búsqueda (navegación / filtros).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptListQuery {
    pub category_id: Option<IdString>,
    pub favorites_only: bool,
    pub trashed_only: bool,
    pub limit: Option<IdString>,
    pub offset: Option<IdString>,
}

/// Entrada para editar un prompt existente (crea nueva versión inmutable, RN-04).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePromptInput {
    pub id: IdString,
    pub title: Option<String>,
    pub body: String,
    pub tags: Vec<String>,
    pub category_id: Option<IdString>,
    pub editor_note: Option<String>,
}

/// Entrada para restaurar una versión histórica como nueva versión vigente (RN-04).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RestoreVersionInput {
    pub prompt_id: IdString,
    pub version_number: IdString,
}

/// Tipo de evento de uso (RN-12).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum UsageKind {
    Copy,
    Open,
    Export,
}

/// Registro idempotente de uso (copiado, apertura o exportación).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecordUsageInput {
    pub prompt_id: IdString,
    pub client_event_id: String,
    pub kind: UsageKind,
}

/// Versión histórica inmutable de un prompt (RF-06, RN-04).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptVersionDto {
    pub version_number: IdString,
    pub title: String,
    pub body: String,
    pub body_size: IdString,
    pub token_estimate: IdString,
    pub change_kind: String,
    pub editor_note: Option<String>,
    pub created_at: String,
}

/// Detalle completo del prompt con su cuerpo actual, tags e historial de versiones.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptDetailDto {
    pub id: IdString,
    pub uuid: String,
    pub title: String,
    pub body: String,
    pub category_id: Option<IdString>,
    pub tags: Vec<String>,
    pub current_version_number: IdString,
    pub status: String,
    pub is_favorite: bool,
    pub use_count: IdString,
    pub last_used_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub versions: Vec<PromptVersionDto>,
}
