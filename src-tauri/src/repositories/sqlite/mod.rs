//! Implementaciones de los puertos sobre SQLite (vía el pool de la app).
//!
//! Alternativa para v2: `repositories/sqlcipher/` implanta los mismos traits
//! sobre una base cifrada, sin tocar servicios ni comandos (RNF-11).

pub mod fts;
pub mod prompt;
pub mod search;

pub use fts::SqliteFtsIndex;
pub use prompt::{SqlitePromptWriterRepo, SqliteVersionRepo};
pub use search::SqliteSearchRepo;
