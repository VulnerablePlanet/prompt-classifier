//! DTOs de categorías y tags para el contrato IPC (D-16/D-18).
//!
//! Mismas reglas que `dto/prompt.rs`: `camelCase` en la frontera, dominio
//! nunca expuesto directo, e ids como [`crate::dto::IdString`] (D-07).

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::dto::IdString;
use crate::repositories::{CategoryRecord, TagRecord};

/// Entrada para crear una categoría (RF-03).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CreateCategoryInput {
    /// Nombre a mostrar; se valida contra el dominio (RN-10).
    pub name: String,
    /// Id de la categoría padre. `None` = raíz del árbol.
    pub parent_id: Option<IdString>,
}

/// Categoría leída por la UI, con su posición en el árbol (D-10).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CategoryDto {
    pub id: IdString,
    pub uuid: String,
    pub name: String,
    /// `None` si es raíz.
    pub parent_id: Option<IdString>,
    /// Camino materializado (`/`/`/padre/`), útil para ordenar y mostrar breadcrumbs.
    pub path: String,
    pub sort_order: IdString,
}

impl From<CategoryRecord> for CategoryDto {
    fn from(record: CategoryRecord) -> Self {
        Self {
            id: IdString::from(record.id),
            uuid: record.uuid,
            name: record.name,
            parent_id: record.parent_id.map(IdString::from),
            path: record.path,
            sort_order: IdString::from(record.sort_order),
        }
    }
}

/// Tag del vocabulario, ordenado por uso para sugerencias (RF-04, RN-09).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TagDto {
    pub id: IdString,
    pub uuid: String,
    pub name: String,
    /// Versión normalizada para URLs/claves (RN-09).
    pub slug: String,
    /// Color opcional asignado por el usuario (v1: siempre `null`).
    pub color: Option<String>,
    pub usage_count: IdString,
}

impl From<TagRecord> for TagDto {
    fn from(record: TagRecord) -> Self {
        Self {
            id: IdString::from(record.id),
            uuid: record.uuid,
            name: record.name,
            slug: record.slug,
            color: record.color,
            usage_count: IdString::from(record.usage_count),
        }
    }
}
