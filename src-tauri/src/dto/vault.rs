//! DTOs para exportación e importación de respaldo de la bóveda (H-10).

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::dto::{IdString, PromptVersionDto};

/// Versión del formato de exportación JSON.
pub const VAULT_EXPORT_VERSION: u32 = 1;

/// Categoría serializada de forma portable (sin ids autoincrementales locales).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VaultCategoryDto {
    pub uuid: String,
    pub name: String,
    pub parent_uuid: Option<String>,
    pub sort_order: IdString,
}

/// Prompt completo con su historial inmutable de versiones y tags.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VaultPromptDto {
    pub uuid: String,
    pub title: String,
    pub category_uuid: Option<String>,
    pub status: String,
    pub is_favorite: bool,
    pub use_count: IdString,
    pub last_used_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub tags: Vec<String>,
    pub versions: Vec<PromptVersionDto>,
}

/// Respaldo completo de `PromptVault` en JSON.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VaultExportDto {
    pub schema_version: u32,
    pub exported_at: String,
    pub categories: Vec<VaultCategoryDto>,
    pub prompts: Vec<VaultPromptDto>,
}

/// Resumen devuelto tras importar un respaldo JSON.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VaultImportSummaryDto {
    pub categories_created: IdString,
    pub prompts_imported: IdString,
    pub prompts_skipped: IdString,
}
