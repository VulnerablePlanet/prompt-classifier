//! Escritura de prompts (CU-01).
//!
//! Aplica las reglas RN-01, RN-04, RN-05, RN-06, RN-13 y la invariante D-14
//! (versión + denormalización + FTS en UNA transacción).

use std::sync::Arc;

use crate::domain::{errors, prompt::Prompt, prompt::PromptStatus};
use crate::dto::CreatePromptInput;
use crate::errors::AppError;
use crate::infrastructure::{clock::Clock, db::Database};
use crate::repositories::sqlite::{SqliteFtsIndex, SqlitePromptWriterRepo, SqliteVersionRepo};
use crate::repositories::{
    FtsIndex, FtsRecord, NewPromptRecord, NewVersionRecord, PromptWriterRepo, VersionRepo,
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
}

impl PromptWriter {
    #[must_use]
    pub fn new(db: Database, clock: Arc<dyn Clock>) -> Self {
        Self {
            db,
            clock,
            prompts: Arc::new(SqlitePromptWriterRepo),
            versions: Arc::new(SqliteVersionRepo),
            fts: Arc::new(SqliteFtsIndex),
        }
    }

    /// Crea un prompt con su versión 1, su denormalización y su indexación FTS.
    ///
    /// # Errors
    /// [`AppError`] de validación (RN-13) o de almacenamiento si la transacción falla.
    pub async fn create(&self, input: CreatePromptInput) -> Result<Prompt, AppError> {
        // 1) Validación de dominio (RN-13), antes de tocar la base.
        let body = input.body.trim();
        errors::validate_prompt_body(body)?;

        let provided_title = input.title.as_deref().unwrap_or_default().trim();
        let title = if provided_title.is_empty() {
            derive_title(body)
        } else {
            provided_title.to_string()
        };
        errors::validate_prompt_title(&title)?;

        // 2) UNA transacción para todo (D-14). Si algo falla, no hay estado parcial.
        let mut transaction = self.db.pool().begin().await?;

        let uuid = uuid::Uuid::now_v7().to_string();
        let now = self.clock.now_iso();

        let prompt_id = self
            .prompts
            .create_prompt(
                &mut transaction,
                &NewPromptRecord {
                    uuid: uuid.clone(),
                    title: title.clone(),
                    preview: preview_of(body),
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
                    body: body.to_string(),
                    body_size,
                    token_estimate: token_estimate(body_size),
                    change_kind: change_kind_for(input.source),
                    created_at: now.clone(),
                },
            )
            .await?;

        self.fts
            .index_new_prompt(
                &mut transaction,
                FtsRecord {
                    prompt_id,
                    title: &title,
                    body,
                    tags: &tags_csv(&input.tags),
                    category: "", // sin categoría todavía en el slice actual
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

/// Las etiquetas se indexan como lista separada por comas.
fn tags_csv(tags: &[String]) -> String {
    tags.join(", ")
}

fn change_kind_for(source: crate::dto::CaptureSource) -> &'static str {
    match source {
        crate::dto::CaptureSource::Import => "import",
        _ => "initial",
    }
}
