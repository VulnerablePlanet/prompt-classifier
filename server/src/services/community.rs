//! Catálogo comunitario: publicación explícita por snapshot inmutable,
//! búsqueda paginada, edición de metadatos, retirada y copias idempotentes
//! (D-43). Todo el texto se devuelve como texto plano (nunca HTML).

use std::collections::{HashMap, HashSet};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgConnection, PgPool, Row};
use time::OffsetDateTime;

use crate::error::{ApiError, ApiResult};
use crate::ids::{is_valid_ulid, new_ulid};
use crate::services::audit::record_audit;
use crate::services::community_marks::viewer_marks;
use crate::state::AppState;
use crate::time_utils::{format_ts, now_utc};
use crate::validation::{
    MAX_BODY_BYTES, MAX_NAME_CHARS, MAX_TAGS_PER_PROMPT, MAX_TAG_LEN, MAX_TITLE_CHARS,
};

const VALID_LICENSES: [&str; 3] = ["CC0-1.0", "CC-BY-4.0", "MIT"];
const EXCERPT_CHARS: usize = 280;
const MAX_PAGE_LIMIT: i64 = 50;
const DEFAULT_PAGE_LIMIT: i64 = 20;

/// Relación de la cuenta autenticada con un prompt del catálogo (ADR-046).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ViewerMarks {
    pub saved: bool,
    pub starred: bool,
    pub is_author: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CommunityPromptSummary {
    pub id: String,
    pub title: String,
    pub excerpt: String,
    pub author_name: String,
    pub tags: Vec<String>,
    pub license: String,
    pub copy_count: i64,
    /// Estrellas de otras cuentas; no incluye la del propio autor.
    pub star_count: i64,
    pub published_at: String,
    /// `null` si la petición es anónima.
    pub viewer: Option<ViewerMarks>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityPrompt {
    pub id: String,
    pub title: String,
    pub excerpt: String,
    pub author_name: String,
    pub tags: Vec<String>,
    pub license: String,
    pub copy_count: i64,
    /// Estrellas de otras cuentas; no incluye la del propio autor.
    pub star_count: i64,
    pub published_at: String,
    /// `null` si la petición es anónima.
    pub viewer: Option<ViewerMarks>,
    pub body: String,
    pub category: Option<String>,
    pub status: String,
    pub current_version_number: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityPromptPage {
    pub items: Vec<CommunityPromptSummary>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishPromptRequest {
    pub local_sync_id: String,
    pub version_number: i64,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub category: Option<String>,
    pub license: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityPromptPatch {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub license: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityListQuery {
    pub q: Option<String>,
    pub category: Option<String>,
    pub tag: Option<String>,
    pub sort: Option<String>,
    pub limit: Option<i64>,
    pub cursor: Option<String>,
}

pub(crate) fn not_found() -> ApiError {
    ApiError::not_found("community.not_found", "prompt comunitario no encontrado")
}

fn forbidden() -> ApiError {
    ApiError::forbidden(
        "community.forbidden",
        "no tienes permiso sobre este prompt comunitario",
    )
}

/// Columnas de `community_prompts cp` que necesita [`row_to_summary`].
pub(crate) const SUMMARY_COLUMNS: &str = "cp.id, cp.title, cp.excerpt, cp.author_name, cp.license,
     cp.copy_count, cp.star_count, cp.published_at";

/// Tamaño de página validado, con el valor por defecto si no se indica.
pub(crate) fn page_limit(raw: Option<i64>) -> ApiResult<i64> {
    let limit = raw.unwrap_or(DEFAULT_PAGE_LIMIT);
    if (1..=MAX_PAGE_LIMIT).contains(&limit) {
        Ok(limit)
    } else {
        Err(ApiError::validation(
            "limit",
            "validation.invalid",
            "limit debe estar entre 1 y 50",
        ))
    }
}

/// Cursor siguiente cuando se pidió una fila de más (`fetched > limit`).
pub(crate) fn next_cursor(fetched: usize, limit: i64, offset: i64) -> Option<String> {
    (i64::try_from(fetched).unwrap_or(0) > limit).then(|| encode_offset(offset + limit))
}

fn encode_offset(offset: i64) -> String {
    URL_SAFE_NO_PAD.encode(format!("o:{offset}").as_bytes())
}

pub(crate) fn decode_offset(raw: &str) -> ApiResult<i64> {
    let invalid = || ApiError::validation("cursor", "validation.invalid", "cursor inválido");
    let bytes = URL_SAFE_NO_PAD
        .decode(raw.as_bytes())
        .map_err(|_| invalid())?;
    let text = String::from_utf8(bytes).map_err(|_| invalid())?;
    let value = text.strip_prefix("o:").ok_or_else(invalid)?;
    let offset = value.parse::<i64>().map_err(|_| invalid())?;
    if offset < 0 {
        return Err(invalid());
    }
    Ok(offset)
}

fn escape_like(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('%');
    for ch in raw.chars() {
        match ch {
            '%' | '_' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            other => out.push(other),
        }
    }
    out.push('%');
    out
}

fn sanitize_plain_text(raw: &str) -> String {
    raw.chars()
        .filter(|ch| !ch.is_control() || *ch == '\n' || *ch == '\t')
        .collect()
}

fn validate_title(raw: &str) -> ApiResult<String> {
    let title = raw.trim();
    if title.is_empty() {
        return Err(ApiError::validation(
            "title",
            "validation.invalid",
            "el título es obligatorio",
        ));
    }
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(ApiError::validation(
            "title",
            "validation.invalid",
            "el título supera los 200 caracteres",
        ));
    }
    Ok(title.to_string())
}

fn validate_body(raw: &str) -> ApiResult<String> {
    let body = sanitize_plain_text(raw);
    if body.trim().is_empty() {
        return Err(ApiError::validation(
            "body",
            "validation.invalid",
            "el cuerpo del prompt es obligatorio",
        ));
    }
    if body.len() > MAX_BODY_BYTES || body.chars().count() > 32768 {
        return Err(ApiError::validation(
            "body",
            "validation.invalid",
            "el cuerpo del prompt supera el tamaño máximo",
        ));
    }
    Ok(body)
}

fn validate_category(raw: Option<&str>) -> ApiResult<Option<String>> {
    match raw {
        None => Ok(None),
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            if trimmed.chars().count() > MAX_NAME_CHARS {
                return Err(ApiError::validation(
                    "category",
                    "validation.invalid",
                    "la categoría supera los 120 caracteres",
                ));
            }
            Ok(Some(trimmed.to_string()))
        }
    }
}

fn validate_tags(raw: &[String]) -> ApiResult<Vec<String>> {
    if raw.len() > MAX_TAGS_PER_PROMPT {
        return Err(ApiError::validation(
            "tags",
            "validation.invalid",
            "demasiados tags",
        ));
    }
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(raw.len());
    for tag in raw {
        let trimmed = tag.trim();
        if trimmed.is_empty() {
            return Err(ApiError::validation(
                "tags",
                "validation.invalid",
                "los tags no pueden estar vacíos",
            ));
        }
        if trimmed.chars().count() > MAX_TAG_LEN {
            return Err(ApiError::validation(
                "tags",
                "validation.invalid",
                "un tag supera los 64 caracteres",
            ));
        }
        if seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    Ok(out)
}

fn validate_license(raw: &str) -> ApiResult<String> {
    if VALID_LICENSES.contains(&raw) {
        Ok(raw.to_string())
    } else {
        Err(ApiError::validation(
            "license",
            "validation.invalid",
            "licencia no permitida",
        ))
    }
}

fn build_excerpt(body: &str) -> String {
    let collapsed = body.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= EXCERPT_CHARS {
        collapsed
    } else {
        let mut excerpt: String = collapsed.chars().take(EXCERPT_CHARS).collect();
        excerpt.push('…');
        excerpt
    }
}

pub(crate) fn row_to_summary(
    row: &sqlx::postgres::PgRow,
    tags: Vec<String>,
    viewer: Option<ViewerMarks>,
) -> Result<CommunityPromptSummary, sqlx::Error> {
    let published_at: OffsetDateTime = row.try_get("published_at")?;
    Ok(CommunityPromptSummary {
        id: row.try_get("id")?,
        title: row.try_get("title")?,
        excerpt: row.try_get("excerpt")?,
        author_name: row.try_get("author_name")?,
        tags,
        license: row.try_get("license")?,
        copy_count: i64::from(row.try_get::<i32, _>("copy_count")?),
        star_count: i64::from(row.try_get::<i32, _>("star_count")?),
        published_at: format_ts(published_at),
        viewer,
    })
}

fn row_to_prompt(
    row: &sqlx::postgres::PgRow,
    tags: Vec<String>,
    viewer: Option<ViewerMarks>,
) -> Result<CommunityPrompt, sqlx::Error> {
    let summary = row_to_summary(row, tags, viewer)?;
    Ok(CommunityPrompt {
        id: summary.id,
        title: summary.title,
        excerpt: summary.excerpt,
        author_name: summary.author_name,
        tags: summary.tags,
        license: summary.license,
        copy_count: summary.copy_count,
        star_count: summary.star_count,
        published_at: summary.published_at,
        viewer: summary.viewer,
        body: row.try_get("body")?,
        category: row.try_get("category")?,
        status: row.try_get("status")?,
        current_version_number: i64::from(row.try_get::<i32, _>("source_version_number")?),
    })
}

const PROMPT_COLUMNS: &str = "id, title, excerpt, author_name, license, copy_count, star_count,
     published_at, body, category, status, source_version_number";

async fn fetch_prompt_row(
    conn: &mut PgConnection,
    id: &str,
) -> Result<Option<sqlx::postgres::PgRow>, sqlx::Error> {
    let sql = format!("SELECT {PROMPT_COLUMNS} FROM community_prompts WHERE id = $1");
    sqlx::query(&sql).bind(id).fetch_optional(&mut *conn).await
}

async fn fetch_published_prompt_row(
    conn: &mut PgConnection,
    id: &str,
) -> Result<Option<sqlx::postgres::PgRow>, sqlx::Error> {
    let sql = format!(
        "SELECT {PROMPT_COLUMNS} FROM community_prompts WHERE id = $1 AND status = 'published'"
    );
    sqlx::query(&sql).bind(id).fetch_optional(&mut *conn).await
}

async fn tags_for_prompt(conn: &mut PgConnection, id: &str) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT tag FROM community_prompt_tags WHERE community_prompt_id = $1 ORDER BY tag",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await
}

pub(crate) async fn load_tags_map(
    pool: &PgPool,
    ids: &[String],
) -> Result<HashMap<String, Vec<String>>, sqlx::Error> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    if ids.is_empty() {
        return Ok(map);
    }
    let rows = sqlx::query(
        "SELECT community_prompt_id, tag
         FROM community_prompt_tags
         WHERE community_prompt_id = ANY($1)
         ORDER BY tag",
    )
    .bind(ids.to_vec())
    .fetch_all(pool)
    .await?;
    for row in rows {
        let prompt_id: String = row.try_get("community_prompt_id")?;
        let tag: String = row.try_get("tag")?;
        map.entry(prompt_id).or_default().push(tag);
    }
    Ok(map)
}

async fn fetch_ownership(
    conn: &mut PgConnection,
    id: &str,
) -> Result<Option<(Option<String>, String)>, sqlx::Error> {
    let row = sqlx::query("SELECT author_id, status FROM community_prompts WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some((row.try_get("author_id")?, row.try_get("status")?)))
}

#[must_use]
pub fn author_display_name(user_id: &str) -> String {
    let prefix: String = user_id.chars().take(8).collect();
    format!("Usuario {prefix}")
}

/// Publica un snapshot inmutable del prompt local (solo email verificado).
///
/// # Errors
/// [`ApiError`] de validación, duplicado (409), cuota diaria (429) o interno.
pub async fn publish(
    state: &AppState,
    user_id: &str,
    request: PublishPromptRequest,
) -> ApiResult<CommunityPrompt> {
    if !is_valid_ulid(&request.local_sync_id) {
        return Err(ApiError::validation(
            "localSyncId",
            "validation.invalid",
            "localSyncId debe ser un ULID",
        ));
    }
    if request.version_number < 1 || request.version_number > i64::from(i32::MAX) {
        return Err(ApiError::validation(
            "versionNumber",
            "validation.invalid",
            "versionNumber debe ser un entero positivo",
        ));
    }
    let title = validate_title(&request.title)?;
    let body = validate_body(&request.body)?;
    let tags = validate_tags(&request.tags)?;
    let category = validate_category(request.category.as_deref())?;
    let license = validate_license(&request.license)?;
    let excerpt = build_excerpt(&body);
    let now = now_utc();
    let version_number = i32::try_from(request.version_number).unwrap_or(i32::MAX);

    let mut tx = state.pool.begin().await?;

    let duplicate = sqlx::query(
        "SELECT id FROM community_prompts
         WHERE author_id = $1 AND local_sync_id = $2 AND source_version_number = $3
           AND status <> 'removed'",
    )
    .bind(user_id)
    .bind(&request.local_sync_id)
    .bind(version_number)
    .fetch_optional(&mut *tx)
    .await?;
    if duplicate.is_some() {
        return Err(ApiError::conflict(
            "community.already_published",
            "esta versión del prompt ya está publicada",
        ));
    }

    let midnight = now.date().midnight().assume_utc();
    let published_today: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM community_prompts
         WHERE author_id = $1 AND published_at >= $2 AND status <> 'removed'",
    )
    .bind(user_id)
    .bind(midnight)
    .fetch_one(&mut *tx)
    .await?;
    if published_today >= state.config.daily_publish_quota {
        let elapsed = now
            .unix_timestamp()
            .saturating_sub(midnight.unix_timestamp());
        let retry = u64::try_from(86_400i64.saturating_sub(elapsed).max(1)).unwrap_or(1);
        return Err(ApiError::too_many(
            "community.publish_quota",
            "has alcanzado la cuota diaria de publicaciones",
            retry,
        ));
    }

    let prompt_id = new_ulid();
    let author_name = author_display_name(user_id);
    let inserted = sqlx::query(
        "INSERT INTO community_prompts
            (id, author_id, author_name, local_sync_id, source_version_number,
             title, body, excerpt, category, license, status, copy_count,
             published_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, 'published', 0, $11, $11)",
    )
    .bind(&prompt_id)
    .bind(user_id)
    .bind(&author_name)
    .bind(&request.local_sync_id)
    .bind(version_number)
    .bind(&title)
    .bind(&body)
    .bind(&excerpt)
    .bind(&category)
    .bind(&license)
    .bind(now)
    .execute(&mut *tx)
    .await;

    match inserted {
        Ok(_) => {}
        Err(sqlx::Error::Database(db)) if db.is_unique_violation() => {
            return Err(ApiError::conflict(
                "community.already_published",
                "esta versión del prompt ya está publicada",
            ));
        }
        Err(error) => return Err(error.into()),
    }

    for tag in &tags {
        sqlx::query("INSERT INTO community_prompt_tags (community_prompt_id, tag) VALUES ($1, $2)")
            .bind(&prompt_id)
            .bind(tag)
            .execute(&mut *tx)
            .await?;
    }

    record_audit(
        &mut tx,
        Some(user_id),
        "user",
        "community.published",
        Some("community_prompt"),
        Some(&prompt_id),
        Some(json!({ "license": license, "versionNumber": version_number })),
    )
    .await?;
    tx.commit().await?;

    Ok(CommunityPrompt {
        id: prompt_id,
        title,
        excerpt,
        author_name,
        tags,
        license,
        copy_count: 0,
        star_count: 0,
        published_at: format_ts(now),
        viewer: Some(ViewerMarks {
            saved: false,
            starred: false,
            is_author: true,
        }),
        body,
        category,
        status: "published".to_string(),
        current_version_number: i64::from(version_number),
    })
}

/// Explora/busca prompts publicados con paginación por cursor opaco.
///
/// # Errors
/// [`ApiError`] de validación de filtros/cursor o interno.
pub async fn list(
    state: &AppState,
    viewer_id: Option<&str>,
    query: CommunityListQuery,
) -> ApiResult<CommunityPromptPage> {
    let q = match query.q {
        None => None,
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.chars().count() > 200 {
                return Err(ApiError::validation(
                    "q",
                    "validation.invalid",
                    "q supera los 200 caracteres",
                ));
            } else {
                Some(trimmed.to_string())
            }
        }
    };
    let category = match query.category {
        None => None,
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.chars().count() > MAX_NAME_CHARS {
                return Err(ApiError::validation(
                    "category",
                    "validation.invalid",
                    "categoría demasiado larga",
                ));
            } else {
                Some(trimmed.to_string())
            }
        }
    };
    let tag = match query.tag {
        None => None,
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.chars().count() > MAX_TAG_LEN {
                return Err(ApiError::validation(
                    "tag",
                    "validation.invalid",
                    "tag inválido",
                ));
            } else {
                Some(trimmed.to_string())
            }
        }
    };
    let sort = query.sort.unwrap_or_else(|| "recent".to_string());
    if !matches!(sort.as_str(), "recent" | "popular" | "stars" | "relevance") {
        return Err(ApiError::validation(
            "sort",
            "validation.invalid",
            "sort debe ser recent, popular, stars o relevance",
        ));
    }
    let limit = page_limit(query.limit)?;
    let offset = match query.cursor {
        None => 0,
        Some(raw) if raw.is_empty() => 0,
        Some(raw) => decode_offset(&raw)?,
    };

    let order_by = match (sort.as_str(), q.is_some()) {
        ("stars", _) => "cp.star_count DESC, cp.published_at DESC, cp.id DESC",
        ("popular", _) => "cp.copy_count DESC, cp.published_at DESC, cp.id DESC",
        ("relevance", true) => {
            "GREATEST(similarity(cp.title, $4), similarity(cp.body, $4)) DESC, cp.published_at DESC, cp.id DESC"
        }
        _ => "cp.published_at DESC, cp.id DESC",
    };
    let sql = format!(
        "SELECT {SUMMARY_COLUMNS}
         FROM community_prompts cp
         WHERE cp.status = 'published'
           AND ($1::text IS NULL OR cp.title ILIKE $1 ESCAPE '\\' OR cp.body ILIKE $1 ESCAPE '\\')
           AND ($2::text IS NULL OR cp.category = $2)
           AND ($3::text IS NULL OR EXISTS (
                 SELECT 1 FROM community_prompt_tags cpt
                 WHERE cpt.community_prompt_id = cp.id AND cpt.tag = $3))
           AND ($4::text IS NULL OR cp.id IS NOT NULL)
         ORDER BY {order_by}
         LIMIT $5 OFFSET $6"
    );
    let pattern = q.as_deref().map(escape_like);
    let rows = sqlx::query(&sql)
        .bind(pattern)
        .bind(category)
        .bind(tag)
        .bind(q)
        .bind(limit.saturating_add(1))
        .bind(offset)
        .fetch_all(&state.pool)
        .await?;

    let next_cursor = next_cursor(rows.len(), limit, offset);
    let rows: Vec<_> = rows
        .into_iter()
        .take(usize::try_from(limit).unwrap_or(0))
        .collect();
    let ids: Vec<String> = rows
        .iter()
        .filter_map(|row| row.try_get::<String, _>("id").ok())
        .collect();
    let mut tags_map = load_tags_map(&state.pool, &ids).await?;
    let mut viewer = viewer_marks(state, viewer_id, &ids).await?;

    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        let id: String = row.try_get("id")?;
        let tags = tags_map.remove(&id).unwrap_or_default();
        items.push(row_to_summary(row, tags, viewer.remove(&id))?);
    }
    Ok(CommunityPromptPage { items, next_cursor })
}

/// Detalle público de un prompt comunitario publicado.
///
/// # Errors
/// [`ApiError`] 404 si no existe o no está publicado.
pub async fn get(
    state: &AppState,
    viewer_id: Option<&str>,
    id: &str,
) -> ApiResult<CommunityPrompt> {
    let mut tx = state.pool.begin().await?;
    let Some(row) = fetch_published_prompt_row(&mut tx, id).await? else {
        return Err(not_found());
    };
    let tags = tags_for_prompt(&mut tx, id).await?;
    tx.commit().await?;
    let viewer = viewer_marks(state, viewer_id, &[id.to_string()])
        .await?
        .remove(id);
    Ok(row_to_prompt(&row, tags, viewer)?)
}

/// Actualiza metadatos (título, tags, licencia) del snapshot propio.
///
/// # Errors
/// [`ApiError`] 404, 403 si no es el autor, o 400 de validación.
pub async fn patch(
    state: &AppState,
    user_id: &str,
    id: &str,
    patch: CommunityPromptPatch,
) -> ApiResult<CommunityPrompt> {
    let title = match patch.title {
        Some(raw) => Some(validate_title(&raw)?),
        None => None,
    };
    let tags = match patch.tags {
        Some(raw) => Some(validate_tags(&raw)?),
        None => None,
    };
    let license = match patch.license {
        Some(raw) => Some(validate_license(&raw)?),
        None => None,
    };
    if title.is_none() && tags.is_none() && license.is_none() {
        return Err(ApiError::validation(
            "body",
            "validation.invalid",
            "no hay cambios que aplicar",
        ));
    }

    let now = now_utc();
    let mut tx = state.pool.begin().await?;
    let Some((author_id, status)) = fetch_ownership(&mut tx, id).await? else {
        return Err(not_found());
    };
    if status == "removed" {
        return Err(not_found());
    }
    if author_id.as_deref() != Some(user_id) {
        return Err(forbidden());
    }

    if let Some(value) = &title {
        sqlx::query("UPDATE community_prompts SET title = $2, updated_at = $3 WHERE id = $1")
            .bind(id)
            .bind(value)
            .bind(now)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(value) = &license {
        sqlx::query("UPDATE community_prompts SET license = $2, updated_at = $3 WHERE id = $1")
            .bind(id)
            .bind(value)
            .bind(now)
            .execute(&mut *tx)
            .await?;
    }
    if title.is_none() && license.is_none() {
        sqlx::query("UPDATE community_prompts SET updated_at = $2 WHERE id = $1")
            .bind(id)
            .bind(now)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(new_tags) = &tags {
        sqlx::query("DELETE FROM community_prompt_tags WHERE community_prompt_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        for tag in new_tags {
            sqlx::query(
                "INSERT INTO community_prompt_tags (community_prompt_id, tag) VALUES ($1, $2)",
            )
            .bind(id)
            .bind(tag)
            .execute(&mut *tx)
            .await?;
        }
    }
    record_audit(
        &mut tx,
        Some(user_id),
        "user",
        "community.updated",
        Some("community_prompt"),
        Some(id),
        None,
    )
    .await?;

    let Some(row) = fetch_prompt_row(&mut tx, id).await? else {
        return Err(not_found());
    };
    let tags_now = tags_for_prompt(&mut tx, id).await?;
    tx.commit().await?;
    let viewer = viewer_marks(state, Some(user_id), &[id.to_string()])
        .await?
        .remove(id);
    Ok(row_to_prompt(&row, tags_now, viewer)?)
}

/// Retira el snapshot publicado por su autor (tombstone lógico).
///
/// # Errors
/// [`ApiError`] 404, 403 o interno.
pub async fn delete(state: &AppState, user_id: &str, id: &str) -> ApiResult<()> {
    let now = now_utc();
    let mut tx = state.pool.begin().await?;
    let Some((author_id, status)) = fetch_ownership(&mut tx, id).await? else {
        return Err(not_found());
    };
    if author_id.as_deref() != Some(user_id) {
        return Err(forbidden());
    }
    if status == "removed" {
        return Ok(());
    }
    sqlx::query(
        "UPDATE community_prompts
         SET status = 'removed', removed_at = $2, updated_at = $2
         WHERE id = $1",
    )
    .bind(id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    record_audit(
        &mut tx,
        Some(user_id),
        "user",
        "community.removed",
        Some("community_prompt"),
        Some(id),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Registra una copia de forma idempotente por `(prompt, usuario, clientEventId)`.
///
/// # Errors
/// [`ApiError`] 400 si el evento es inválido, 404 si el prompt no está publicado.
pub async fn copy(
    state: &AppState,
    user_id: &str,
    id: &str,
    client_event_id: &str,
) -> ApiResult<()> {
    let event_id = client_event_id.trim();
    if event_id.is_empty() || event_id.chars().count() > 128 {
        return Err(ApiError::validation(
            "clientEventId",
            "validation.invalid",
            "clientEventId inválido",
        ));
    }
    let now = now_utc();
    let mut tx = state.pool.begin().await?;
    let exists = sqlx::query(
        "SELECT id FROM community_prompts WHERE id = $1 AND status = 'published' FOR NO KEY UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    if exists.is_none() {
        return Err(not_found());
    }
    let inserted = sqlx::query(
        "INSERT INTO community_copy_events (community_prompt_id, user_id, client_event_id, created_at)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (community_prompt_id, user_id, client_event_id) DO NOTHING",
    )
    .bind(id)
    .bind(user_id)
    .bind(event_id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    if inserted.rows_affected() == 1 {
        sqlx::query("UPDATE community_prompts SET copy_count = copy_count + 1 WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}
