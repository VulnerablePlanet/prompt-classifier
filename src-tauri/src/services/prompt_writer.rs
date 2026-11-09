//! Escritura de prompts (CU-01).
//!
//! Aplica las reglas RN-01, RN-04, RN-05, RN-06, RN-13 y la invariante D-14
//! (versión + denormalización + FTS en UNA transacción).

use std::sync::Arc;

use crate::domain::{errors, prompt::sanitize_prompt_body, prompt::Prompt, prompt::PromptStatus};
use crate::dto::CreatePromptInput;
use crate::errors::AppError;
use crate::infrastructure::{clock::Clock, db::Database};
use crate::repositories::sqlite::{
    SqliteCategoryRepo, SqliteFtsIndex, SqlitePromptWriterRepo, SqliteTagRepo, SqliteVersionRepo,
};
use crate::repositories::{
    CategoryRepo, FtsIndex, FtsRecord, NewPromptRecord, NewVersionRecord, PromptWriterRepo,
    TagRepo, VersionRepo,
};

/// Caracteres del cuerpo que se denormalizan en `body_preview` (D-11).
pub const PREVIEW_CHARS: usize = 500;
/// Caracteres del título cuando el usuario no proporciona uno.
const DERIVED_TITLE_CHARS: usize = 80;
/// Heurística de tokens para español (aproximada; solo métrica, no facturación).
const CHARS_PER_TOKEN: i64 = 5;

pub struct PromptWriter {
    db: Database,
    clock: Arc<dyn Clock>,
    prompts: Arc<dyn PromptWriterRepo>,
    versions: Arc<dyn VersionRepo>,
    fts: Arc<dyn FtsIndex>,
    tags: Arc<dyn TagRepo>,
    categories: Arc<dyn CategoryRepo>,
}

impl PromptWriter {
    #[must_use]
    pub fn db(&self) -> &Database {
        &self.db
    }

    #[must_use]
    pub fn new(db: Database, clock: Arc<dyn Clock>) -> Self {
        Self {
            db,
            clock,
            prompts: Arc::new(SqlitePromptWriterRepo),
            versions: Arc::new(SqliteVersionRepo),
            fts: Arc::new(SqliteFtsIndex),
            tags: Arc::new(SqliteTagRepo),
            categories: Arc::new(SqliteCategoryRepo),
        }
    }

    /// Crea un prompt con su versión 1, su denormalización, sus tags y su
    /// indexación FTS, todo en una sola transacción (D-14).
    ///
    /// # Errors
    /// [`AppError`] de validación (RN-13, RN-09) o de almacenamiento si la
    /// transacción falla.
    pub async fn create(&self, input: CreatePromptInput) -> Result<Prompt, AppError> {
        // 1) Saneado y validación de dominio (RN-13), antes de tocar la base.
        //    El saneado quita los caracteres de control, incluidos los
        //    delimitadores que el excerpt usa para marcar coincidencias
        //    (`domain::excerpt`): así un prompt no puede fingir una
        //    coincidencia de búsqueda ni colarse como marcado.
        let body = sanitize_prompt_body(input.body.trim());
        errors::validate_prompt_body(&body)?;

        let provided_title = input.title.as_deref().unwrap_or_default().trim();
        let title = if provided_title.is_empty() {
            derive_title(&body)
        } else {
            provided_title.to_string()
        };
        errors::validate_prompt_title(&title)?;

        // 2) Normalización del vocabulario (RN-09): nombres únicos, sin repetir.
        let wanted_tags = normalize_tag_names(&input.tags)?;

        // 3) UNA transacción para todo (D-14). Si algo falla, no hay estado parcial.
        //    `BEGIN IMMEDIATE`: la tx lee (categoría, tags) antes de escribir;
        //    diferida, fallaría con BUSY_SNAPSHOT ante un guardado concurrente.
        let mut transaction = self.db.begin_write().await?;

        let uuid = uuid::Uuid::now_v7().to_string();
        let now = self.clock.now_iso();

        // La categoría se valida acá adentro para que el fallo aborte la tx. La
        // misma lectura trae el nombre que se indexa en FTS más abajo.
        let category = match input.category_id.as_ref() {
            Some(raw) => {
                let parsed = parse_optional_id(raw, "categoryId")?;
                let name = load_category_name(&self.categories, &mut transaction, parsed).await?;
                Some((parsed, name))
            }
            None => None,
        };
        let category_id = category.as_ref().map(|(id, _)| *id);

        let prompt_id = self
            .prompts
            .create_prompt(
                &mut transaction,
                &NewPromptRecord {
                    uuid: uuid.clone(),
                    title: title.clone(),
                    preview: preview_of(&body),
                    category_id,
                    created_at: now.clone(),
                },
            )
            .await?;

        let body_size = body.len() as i64;
        self.versions
            .insert_version(
                &mut transaction,
                &NewVersionRecord {
                    prompt_id,
                    version_number: 1, // RN-05
                    title: title.clone(),
                    body: body.clone(),
                    body_size,
                    token_estimate: token_estimate(body_size),
                    change_kind: change_kind_for(input.source),
                    created_at: now.clone(),
                },
            )
            .await?;

        // Resolución del vocabulario DENTRO de la tx (D-33).
        let resolved_tags = self
            .tags
            .resolve_tags(&mut transaction, &wanted_tags, &now)
            .await?;
        let tag_ids: Vec<i64> = resolved_tags.iter().map(|tag| tag.id).collect();

        assign_tags(&self.tags, &mut transaction, prompt_id, &tag_ids, &now).await?;

        let tags_csv = resolved_tags
            .iter()
            .map(|tag| tag.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");

        self.fts
            .index_new_prompt(
                &mut transaction,
                FtsRecord {
                    prompt_id,
                    title: &title,
                    body: &body,
                    tags: &tags_csv,
                    // El nombre de la categoría se indexa para que la búsqueda
                    // también encuentre prompts por su categoría.
                    category: category.as_ref().map_or("", |(_, name)| name.as_str()),
                },
            )
            .await?;

        transaction.commit().await?;

        Ok(Prompt {
            id: prompt_id,
            uuid,
            title,
            current_version_number: 1,
            status: PromptStatus::Active,
            is_favorite: false,
            use_count: 0,
            created_at: now.clone(),
            updated_at: now,
        })
    }
}

/// Título automático: primera línea no vacía, acotada.
fn derive_title(body: &str) -> String {
    let first_line = body.lines().find(|line| !line.trim().is_empty());
    let source = first_line.map_or(body.trim(), |line| line.trim());
    source.chars().take(DERIVED_TITLE_CHARS).collect()
}

/// `body_preview` acotado por caracteres (no bytes): respeta límites de Unicode.
fn preview_of(body: &str) -> String {
    body.chars().take(PREVIEW_CHARS).collect()
}

/// Estimación de tokens: `bytes / CHARS_PER_TOKEN` (división entera redondeando arriba).
fn token_estimate(body_size: i64) -> i64 {
    (body_size + CHARS_PER_TOKEN - 1) / CHARS_PER_TOKEN
}

/// RN-09: normaliza y deduplica los nombres de tags entrantes, descartando los
/// vacíos. Devuelve la lista canónica a resolver.
///
/// # Errors
/// [`AppError`] de validación si algún nombre supera el límite del dominio o si
/// la cantidad final de tags excede [`MAX_TAGS_PER_PROMPT`].
fn normalize_tag_names(raw: &[String]) -> Result<Vec<String>, AppError> {
    use crate::domain::tag::validate_tag_name;

    let mut normalized: Vec<String> = Vec::with_capacity(raw.len());
    for name in raw {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            continue;
        }
        validate_tag_name(trimmed)?;
        normalized.push(trimmed.to_string());
    }
    // RN-09: la deduplicación es completa (no solo adyacente) e insensible a
    // mayúsculas, igual que `COLLATE NOCASE` de la columna `tag.name`. Así la
    // lista canónica es la que de verdad se resuelve a ids.
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    normalized.retain(|name| seen.insert(name.to_ascii_lowercase()));

    // RN-09: el tope se mide sobre la lista canónica (la que realmente se
    // resuelve a ids y alimenta el `IN (...)` de `usage_count`), no sobre la
    // entrada cruda, para que el rechazo ocurra antes de abrir la tx.
    if normalized.len() > errors::MAX_TAGS_PER_PROMPT {
        return Err(AppError::validation(
            "tag.too_many",
            format!(
                "un prompt no puede tener más de {} tags",
                errors::MAX_TAGS_PER_PROMPT
            ),
            Some("tags".to_string()),
        ));
    }

    Ok(normalized)
}

/// Convierte un [`crate::dto::IdString`] a `i64`.
///
/// # Errors
/// [`AppError`] de validación si el texto no es un entero válido.
fn parse_optional_id(raw: &crate::dto::IdString, field: &'static str) -> Result<i64, AppError> {
    raw.0.parse::<i64>().map_err(|_| {
        AppError::validation(
            "prompt.id.invalid",
            format!("el id del campo {field} no es un número válido"),
            Some(field.to_string()),
        )
    })
}

/// Lee el nombre de la categoría asignada, verificando de paso que existe.
/// Una sola consulta sirve a la validación y a la indexación FTS.
///
/// # Errors
/// [`AppError`] `not_found` si la categoría no existe.
async fn load_category_name(
    categories: &Arc<dyn CategoryRepo>,
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    category_id: i64,
) -> Result<String, AppError> {
    categories
        .find_by_id(transaction, category_id)
        .await?
        .map(|category| category.name)
        .ok_or_else(|| {
            AppError::not_found(
                "category.not_found",
                format!("la categoría {category_id} no existe"),
            )
        })
}

/// Escribe las filas de `prompt_tag` y actualiza `usage_count` (D-34).
async fn assign_tags(
    tags: &Arc<dyn TagRepo>,
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    prompt_id: i64,
    tag_ids: &[i64],
    now: &str,
) -> Result<(), AppError> {
    // Sin tags no hay ni INSERT ni `bump_usage` que hacer (`bump_usage` con
    // lista vacía ya es un no-op).
    if tag_ids.is_empty() {
        return Ok(());
    }

    // Una sola sentencia multi-fila en vez de un INSERT por tag: mismo patrón
    // que D-34 para `usage_count`, y evita hasta 32 round-trips en la
    // transacción del guardado.
    let filas = std::iter::repeat("(?, ?, ?)")
        .take(tag_ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "INSERT INTO prompt_tag (prompt_id, tag_id, assigned_at)
         VALUES {filas}
         ON CONFLICT (prompt_id, tag_id) DO NOTHING"
    );

    let mut query = sqlx::query(&sql);
    for tag_id in tag_ids {
        query = query.bind(prompt_id).bind(tag_id).bind(now);
    }
    query.execute(&mut **transaction).await?;

    tags.bump_usage(transaction, tag_ids).await?;
    Ok(())
}

fn change_kind_for(source: crate::dto::CaptureSource) -> &'static str {
    match source {
        crate::dto::CaptureSource::Import => "import",
        _ => "initial",
    }
}
