//! Búsqueda de prompts (CU-03).

use std::sync::Arc;

use crate::domain::excerpt::to_segments;
use crate::domain::search::sanitize_fts_match;
use crate::dto::{ExcerptSegment, IdString, SearchHitDto, SearchQuery, SearchResultDto};
use crate::errors::AppError;
use crate::infrastructure::db::Database;
use crate::repositories::sqlite::SqliteSearchRepo;
use crate::repositories::{SearchHit, SearchRepo};

/// Tope de resultados por página para no llenar el IPC de objetos pesados.
pub(crate) const DEFAULT_LIMIT: i64 = 50;
pub(crate) const MAX_LIMIT: i64 = 200;

#[derive(Clone)]
pub struct SearchService {
    db: Database,
    search: Arc<dyn SearchRepo>,
}

impl SearchService {
    #[must_use]
    pub fn new(db: Database) -> Self {
        Self {
            db,
            search: Arc::new(SqliteSearchRepo),
        }
    }

    /// Ejecuta la búsqueda FTS5 con patrón sanitizado, ranking y resaltado.
    ///
    /// # Errors
    /// [`AppError`] de almacenamiento si la consulta falla.
    pub async fn search(&self, query: SearchQuery) -> Result<SearchResultDto, AppError> {
        let raw = query.text.as_deref().unwrap_or_default();
        let pattern = sanitize_fts_match(raw);

        if pattern.is_empty() {
            return Ok(SearchResultDto {
                items: Vec::new(),
                has_more: false,
            });
        }

        let limit = parse_count(query.limit.as_ref(), DEFAULT_LIMIT)?.clamp(1, MAX_LIMIT);
        let offset = parse_count(query.offset.as_ref(), 0)?.max(0);

        // Se pide UN resultado de más: si llegan `limit + 1`, hay página
        // siguiente. Es la forma barata de saberlo, sin `COUNT(*)`.
        //
        // Antes se comparaba `hits.len() == limit`, que da `true` también
        // cuando hay exactamente `limit` resultados y no hay página siguiente:
        // la UI habría ofrecido "cargar más" para siempre.
        let mut hits = self
            .search
            .search(self.db.pool(), &pattern, limit + 1, offset)
            .await?;

        let has_more = hits.len() as i64 > limit;
        if has_more {
            // `limit` viene acotado a 1..=MAX_LIMIT, así que el cast no falla;
            // se usa `try_from` porque `cast_sign_loss` está denegado.
            let visibles = usize::try_from(limit).unwrap_or(hits.len());
            hits.truncate(visibles);
        }

        let items = hits.into_iter().map(SearchHitDto::from).collect();

        Ok(SearchResultDto { items, has_more })
    }
}

impl From<SearchHit> for SearchHitDto {
    fn from(hit: SearchHit) -> Self {
        Self {
            id: hit.id.into(),
            title: hit.title,
            // El repositorio devuelve el snippet con los delimitadores crudos
            // de FTS5; acá se traduce a segmentos planos. El servicio es la
            // capa que conoce el formato del IPC, no el SQL.
            excerpt: to_segments(&hit.excerpt)
                .into_iter()
                .map(ExcerptSegment::from)
                .collect(),
            is_favorite: hit.is_favorite,
            use_count: hit.use_count.into(),
            updated_at: hit.updated_at,
        }
    }
}

/// Convierte un [`IdString`] opcional en `i64` para la paginacion.
///
/// # Errors
/// [`AppError`] de validacion si el texto no es un entero valido.
pub(crate) fn parse_count(value: Option<&IdString>, default: i64) -> Result<i64, AppError> {
    value
        .map(|v| {
            v.0.parse::<i64>().map_err(|_| {
                AppError::validation("search.pagination", "limit/offset invalido", None)
            })
        })
        .transpose()
        .map(|opt| opt.unwrap_or(default))
}
