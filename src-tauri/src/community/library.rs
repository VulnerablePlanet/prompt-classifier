//! Puente entre la biblioteca local y el catálogo comunitario (D-43, D-46).
//!
//! Publicar lee el snapshot en Rust a partir del id local: la UI nunca elige qué
//! cuerpo sale del dispositivo. Importar crea un prompt local independiente y
//! deja la atribución (autor, licencia y origen) en la nota de su versión 1.

use sqlx::Row;

use crate::domain::sync::new_ulid;
use crate::dto::{CaptureSource, CreatePromptInput, PromptDto};
use crate::errors::AppError;
use crate::infrastructure::db::Database;
use crate::services::{PromptReader, PromptWriter};

use super::dto::{
    CommunityPromptDto, CopyCommunityPromptInput, PublishCommunityPromptInput,
    PublishLocalPromptInput,
};
use super::service::CommunityService;

/// Publica la versión vigente de un prompt de la biblioteca.
///
/// # Errors
/// [`AppError`] `prompt.not_found`, `prompt.trashed`, de almacenamiento o los
/// de [`CommunityService::publish_prompt`].
pub async fn publish_local(
    community: &CommunityService,
    db: &Database,
    reader: &PromptReader,
    input: PublishLocalPromptInput,
) -> Result<CommunityPromptDto, AppError> {
    let detail = reader.get(&input.prompt_id).await?;
    if detail.status != "active" {
        return Err(AppError::conflict(
            "prompt.trashed",
            "el prompt está en la papelera",
        ));
    }
    let row = sqlx::query(
        "SELECT p.sync_id, c.name AS category
         FROM prompt p LEFT JOIN category c ON c.id = p.category_id
         WHERE p.uuid = ?1",
    )
    .bind(&detail.uuid)
    .fetch_one(db.pool())
    .await?;
    community
        .publish_prompt(PublishCommunityPromptInput {
            local_sync_id: row.try_get("sync_id")?,
            version_number: detail.current_version_number,
            title: detail.title,
            body: detail.body,
            tags: detail.tags,
            category: row.try_get("category")?,
            license: input.license,
        })
        .await
}

/// Copia un prompt del catálogo a la biblioteca local.
///
/// Registrar la copia en el servidor es secundario: si falla, el prompt ya está
/// guardado y la importación se da por buena.
///
/// # Errors
/// [`AppError`] `community.not_found`, de red, validación o almacenamiento.
pub async fn import_to_library(
    community: &CommunityService,
    writer: &PromptWriter,
    id: &str,
) -> Result<PromptDto, AppError> {
    let source = community.get_prompt(id).await?;
    let attribution = format!(
        "{} · {} · community:{}",
        source.author_name, source.license, source.id
    );
    let prompt = writer
        .create_with_note(
            CreatePromptInput {
                title: Some(source.title),
                body: source.body,
                tags: source.tags,
                category_id: None,
                source: CaptureSource::Import,
            },
            Some(attribution),
        )
        .await?;

    let signed_in = matches!(community.session_status().await, Ok(status) if status.authenticated);
    if signed_in {
        let copy = CopyCommunityPromptInput {
            id: source.id,
            client_event_id: format!("import-{}", new_ulid()),
        };
        if let Err(error) = community.copy_prompt(copy).await {
            tracing::warn!(code = %error.code, "no se pudo registrar la copia comunitaria");
        }
    }
    Ok(PromptDto::from(prompt))
}
