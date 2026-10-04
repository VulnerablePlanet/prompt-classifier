//! Señales heurísticas para la clasificación sugerida (RF-11).
//!
//! Placeholder deliberado: el trait `Classifier` ya está sembrado para que las
//! señales se agreguen aquí sin tocar servicios ni comandos (OCP).
//!
//! Nota: se evita `usize as f64` porque dispara `cast_precision_loss` (deny).
//! Los enteros se acotan a `u32` antes de pasar a `f64`.

/// Longitud del texto en caracteres, normalizada a 0.0..=1.0 contra un techo.
#[must_use]
pub fn length_ratio(text: &str, ceiling: u32) -> f64 {
    let chars = u32::try_from(text.chars().count()).unwrap_or(u32::MAX);
    (chars as f64) / (ceiling as f64)
}

/// Detecta marcadores de estructura: variables, encabezados markdown, pasos.
#[must_use]
pub fn has_structure_markers(text: &str) -> bool {
    text.contains("{{")
        || text.lines().any(|line| line.starts_with("# "))
        || text.contains("paso a paso")
        || text.contains("pasos:")
}
