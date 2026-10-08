//! Servicios: casos de uso y dueños de la transacción (FASE 3).
//!
//! Invariante: un caso de uso abre la transacción, orquesta repositorios y
//! hace commit. Ningún repositorio gestiona su propia transacción.

pub mod category_service;
pub mod classifier;
pub mod prompt_writer;
pub mod search;
pub mod tag_service;

pub use category_service::CategoryService;
pub use prompt_writer::PromptWriter;
pub use search::SearchService;
pub use tag_service::TagService;
