//! Puerto de clasificación (RF-11, sección 3.2 de la FASE 2).
//!
//! OCP: agregar `EmbeddingClassifier` en v2 es implementar este trait en un
//! archivo nuevo. `PromptWriter` no se modifica.

use async_trait::async_trait;

pub mod heuristic;

#[derive(Debug, Clone)]
pub struct Suggestion {
    pub label: String,
    pub kind: SuggestionKind,
    /// 0.0..=1.0. Por debajo del umbral configurado no se sugiere nada.
    pub confidence: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SuggestionKind {
    Category,
    Tag,
}

/// Heurísticas locales de clasificación. Sin red, sin modelos externos.
#[async_trait]
pub trait Classifier: Send + Sync {
    /// Sugiere clasificación para un texto. NUNCA se aplica automáticamente:
    /// la restricción de diseño es que el usuario siempre acepta o rechaza.
    async fn suggest(&self, text: &str) -> Vec<Suggestion>;
}

/// Clasificador heurístico de v1.
///
/// En este slice no sugiere nada: preferimos no sugerir a sugerir mal y
/// ensuciar el vocabulario (RN-09). Las señales (similitud TF-IDF, longitud,
/// estructura, recencia) se implementan en `heuristic.rs` sin cambiar este
/// trait ni los servicios.
#[derive(Debug, Default, Clone, Copy)]
pub struct HeuristicClassifier;

#[async_trait]
impl Classifier for HeuristicClassifier {
    async fn suggest(&self, _text: &str) -> Vec<Suggestion> {
        Vec::new()
    }
}
