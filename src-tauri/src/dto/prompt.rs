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

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SearchHitDto {
    pub id: IdString,
    pub title: String,
    /// Fragmento con `<mark>` alrededor de las coincidencias (FTS5 snippet).
    pub excerpt: String,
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
