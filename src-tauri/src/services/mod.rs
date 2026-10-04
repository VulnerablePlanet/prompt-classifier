//! Servicios: casos de uso y dueños de la transacción (FASE 3).
//!
//! Invariante: un caso de uso abre la transacción, orquesta repositorios y
//! hace commit. Ningún repositorio gestiona su propia transacción.

pub mod classifier;
pub mod prompt_writer;
pub mod search;

pub use prompt_writer::PromptWriter;
pub use search::SearchService;
