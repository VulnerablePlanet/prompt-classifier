//! Lectura de prompts para biblioteca, filtros y vista de detalle (H-02).

use std::sync::Arc;

use crate::dto::{
    ExcerptSegment, IdString, PromptDetailDto, PromptListQuery, PromptVersionDto, SearchHitDto,
    SearchResultDto,
};
use crate::errors::AppError;
use crate::infrastructure::db::Database;
use crate::repositories::sqlite::{SqliteCategoryRepo, SqlitePromptReaderRepo};
use crate::repositories::{CategoryRepo, PromptListFilter, PromptReaderRepo};
use crate::services::prompt_writer::parse_id;
use crate::services::search::{parse_count, DEFAULT_LIMIT, MAX_LIMIT};

#[derive(Clone)]
pub struct PromptReader {
    db: Database,
    reader: Arc<dyn PromptReaderRepo>,
    categories: Arc<dyn CategoryRepo>,
}

impl PromptReader {
    #[must_use]
    pub fn new(db: Database) -> Self {
        Self {
            db,
            reader: Arc::new(SqlitePromptReaderRepo),
            categories: Arc::new(SqliteCategoryRepo),
        }
    }

    /// Lista prompts ordenados por actualización reciente con paginación y filtros.
    ///
    /// # Errors
    /// [`AppError`] `validation`, `not_found` (si la categoría no existe) o `storage`.
    pub async fn list(&self, query: PromptListQuery) -> Result<SearchResultDto, AppError> {
        let limit = parse_count(query.limit.as_ref(), DEFAULT_LIMIT)?.clamp(1, MAX_LIMIT);
        let offset = parse_count(query.offset.as_ref(), 0)?.max(0);

        let category_path_prefix = match query.category_id.as_ref() {
            Some(raw) => {
                let category_id = parse_id(raw, "categoryId")?;
                let mut tx = self.db.pool().begin().await?;
                let category = self
                    .categories
                    .find_by_id(&mut tx, category_id)
                    .await?
                    .ok_or_else(|| {
                        AppError::not_found(
                            "category.not_found",
                            format!("la categoría {category_id} no existe"),
                        )
                    })?;
                Some(category.path)
            }
            None => None,
        };

        let mut hits = self
            .reader
            .list_prompts(
                self.db.pool(),
                &PromptListFilter {
                    category_path_prefix,
                    favorites_only: query.favorites_only,
                    trashed_only: query.trashed_only,
                    limit: limit + 1,
                    offset,
                },
            )
            .await?;

        let has_more = hits.len() as i64 > limit;
        if has_more {
            let visibles = usize::try_from(limit).unwrap_or(hits.len());
            hits.truncate(visibles);
        }

        let items = hits
            .into_iter()
            .map(|hit| SearchHitDto {
                id: hit.id.into(),
                title: hit.title,
                excerpt: if hit.excerpt.is_empty() {
                    Vec::new()
                } else {
                    vec![ExcerptSegment {
                        text: hit.excerpt,
                        matched: false,
                    }]
                },
                is_favorite: hit.is_favorite,
                use_count: hit.use_count.into(),
                updated_at: hit.updated_at,
            })
            .collect();

        Ok(SearchResultDto { items, has_more })
    }

    /// Devuelve el detalle completo del prompt, tags y todas sus versiones.
    ///
    /// # Errors
    /// [`AppError`] `validation`, `not_found` o `storage`.
    pub async fn get(&self, id: &IdString) -> Result<PromptDetailDto, AppError> {
        let prompt_id = parse_id(id, "id")?;
        let record = self
            .reader
            .get_prompt_detail(self.db.pool(), prompt_id)
            .await?
            .ok_or_else(|| {
                AppError::not_found(
                    "prompt.not_found",
                    format!("el prompt {prompt_id} no existe"),
                )
            })?;

        Ok(PromptDetailDto {
            id: record.id.into(),
            uuid: record.uuid,
            title: record.title,
            body: record.body,
            category_id: record.category_id.map(IdString::from),
            tags: record.tags,
            current_version_number: record.current_version_number.into(),
            status: record.status,
            is_favorite: record.is_favorite,
            use_count: record.use_count.into(),
            last_used_at: record.last_used_at,
            created_at: record.created_at,
            updated_at: record.updated_at,
            versions: record
                .versions
                .into_iter()
                .map(|version| PromptVersionDto {
                    version_number: version.version_number.into(),
                    title: version.title,
                    body: version.body,
                    body_size: version.body_size.into(),
                    token_estimate: version.token_estimate.into(),
                    change_kind: version.change_kind,
                    editor_note: version.editor_note,
                    created_at: version.created_at,
                })
                .collect(),
        })
    }
}
