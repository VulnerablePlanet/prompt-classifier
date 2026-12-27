//! Implementaciones de los puertos sobre SQLite (vía el pool de la app).
//!
//! Alternativa para v2: `repositories/sqlcipher/` implanta los mismos traits
//! sobre una base cifrada, sin tocar servicios ni comandos (RNF-11).

pub mod category;
pub mod fts;
pub mod outbox;
pub mod prompt;
pub mod search;
#[cfg(feature = "community")]
pub mod sync_apply;
pub mod tag;

pub use category::SqliteCategoryRepo;
pub use fts::SqliteFtsIndex;
pub use outbox::{SqliteOutboxRepo, SqliteSyncStateRepo};
pub use prompt::{SqlitePromptReaderRepo, SqlitePromptWriterRepo, SqliteVersionRepo};
pub use search::SqliteSearchRepo;
#[cfg(feature = "community")]
pub use sync_apply::SqliteSyncApplyRepo;
pub use tag::SqliteTagRepo;
