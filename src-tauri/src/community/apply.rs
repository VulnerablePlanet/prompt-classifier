//! Parseo puro de payloads remotos de sincronización (D-42).
//!
//! Los cambios que llegan por pull traen el snapshot JSON que otro dispositivo
//! encoló. Acá se valida la forma mínima y se normalizan campos antes de que
//! `SqliteSyncApplyRepo` los aplique en una sola transacción. Un payload
//! inválido se descarta (se cuenta como `skipped`) sin abortar el lote.

use serde::Deserialize;
use serde_json::Value;

use crate::domain::sync::SyncEntityType;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptPayload {
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub category_sync_id: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub is_favorite: bool,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub current_version_number: Option<i64>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionPayload {
    pub prompt_sync_id: String,
    pub version_number: i64,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub body_size: Option<i64>,
    #[serde(default)]
    pub token_estimate: Option<i64>,
    #[serde(default)]
    pub change_kind: Option<String>,
    #[serde(default)]
    pub editor_note: Option<String>,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptTagPayload {
    pub prompt_sync_id: String,
    pub tag_sync_id: String,
    #[serde(default)]
    pub assigned_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryPayload {
    pub name: String,
    #[serde(default)]
    pub slug: String,
    #[serde(default)]
    pub parent_sync_id: Option<String>,
    #[serde(default)]
    pub sort_order: Option<i64>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagPayload {
    pub name: String,
    #[serde(default)]
    pub slug: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Valida y normaliza un payload de prompt activo.
#[must_use]
pub fn parse_prompt(value: &Value) -> Option<PromptPayload> {
    let mut parsed: PromptPayload = serde_json::from_value(value.clone()).ok()?;
    parsed.title = non_empty(&parsed.title)?;
    if parsed.body.trim().is_empty() {
        return None;
    }
    parsed.status = Some(match parsed.status.as_deref() {
        Some("trashed") => "trashed".to_string(),
        _ => "active".to_string(),
    });
    parsed.current_version_number = Some(parsed.current_version_number.unwrap_or(1).max(1));
    parsed.category_sync_id = parsed
        .category_sync_id
        .filter(|id| SyncEntityType::is_valid_ulid(id));
    if parsed.created_at.is_empty() {
        parsed.created_at = parsed.updated_at.clone();
    }
    if parsed.updated_at.is_empty() {
        parsed.updated_at = parsed.created_at.clone();
    }
    if parsed.created_at.is_empty() {
        return None;
    }
    Some(parsed)
}

/// Valida y normaliza un payload de versión inmutable.
#[must_use]
pub fn parse_version(value: &Value) -> Option<VersionPayload> {
    let mut parsed: VersionPayload = serde_json::from_value(value.clone()).ok()?;
    if !SyncEntityType::is_valid_ulid(&parsed.prompt_sync_id) {
        return None;
    }
    if parsed.version_number < 1 || parsed.version_number > i64::from(i32::MAX) {
        return None;
    }
    parsed.title = non_empty(&parsed.title)?;
    if parsed.body.trim().is_empty() {
        return None;
    }
    let computed_size = i64::try_from(parsed.body.len()).unwrap_or(i64::MAX);
    parsed.body_size = Some(parsed.body_size.unwrap_or(0).max(computed_size).max(1));
    parsed.token_estimate = Some(parsed.token_estimate.unwrap_or(0).max(0));
    parsed.change_kind = Some(match parsed.change_kind.as_deref() {
        Some("initial") => "initial".to_string(),
        Some("restore") => "restore".to_string(),
        Some("import") => "import".to_string(),
        _ => "edit".to_string(),
    });
    parsed.editor_note = parsed.editor_note.and_then(|note| non_empty(&note));
    if parsed.created_at.is_empty() {
        return None;
    }
    Some(parsed)
}

/// Valida un payload de relación prompt↔tag.
#[must_use]
pub fn parse_prompt_tag(value: &Value) -> Option<PromptTagPayload> {
    let parsed: PromptTagPayload = serde_json::from_value(value.clone()).ok()?;
    if !SyncEntityType::is_valid_ulid(&parsed.prompt_sync_id)
        || !SyncEntityType::is_valid_ulid(&parsed.tag_sync_id)
    {
        return None;
    }
    if parsed.assigned_at.is_empty() {
        return None;
    }
    Some(parsed)
}

/// Valida y normaliza un payload de categoría.
#[must_use]
pub fn parse_category(value: &Value) -> Option<CategoryPayload> {
    let mut parsed: CategoryPayload = serde_json::from_value(value.clone()).ok()?;
    parsed.name = non_empty(&parsed.name)?;
    if parsed.slug.trim().is_empty() {
        parsed.slug = crate::domain::tag::slugify(&parsed.name);
    } else {
        parsed.slug = parsed.slug.trim().to_string();
    }
    parsed.parent_sync_id = parsed
        .parent_sync_id
        .filter(|id| SyncEntityType::is_valid_ulid(id));
    parsed.sort_order = Some(parsed.sort_order.unwrap_or(0));
    if parsed.created_at.is_empty() {
        parsed.created_at = parsed.updated_at.clone();
    }
    if parsed.updated_at.is_empty() {
        parsed.updated_at = parsed.created_at.clone();
    }
    if parsed.created_at.is_empty() {
        return None;
    }
    Some(parsed)
}

/// Valida y normaliza un payload de tag.
#[must_use]
pub fn parse_tag(value: &Value) -> Option<TagPayload> {
    let mut parsed: TagPayload = serde_json::from_value(value.clone()).ok()?;
    parsed.name = non_empty(&parsed.name)?;
    if parsed.slug.trim().is_empty() {
        parsed.slug = crate::domain::tag::slugify(&parsed.name);
    } else {
        parsed.slug = parsed.slug.trim().to_string();
    }
    parsed.status = Some(match parsed.status.as_deref() {
        Some("trashed") => "trashed".to_string(),
        _ => "active".to_string(),
    });
    parsed.color = parsed.color.and_then(|color| non_empty(&color));
    if parsed.created_at.is_empty() {
        parsed.created_at = parsed.updated_at.clone();
    }
    if parsed.updated_at.is_empty() {
        parsed.updated_at = parsed.created_at.clone();
    }
    if parsed.created_at.is_empty() {
        return None;
    }
    Some(parsed)
}
