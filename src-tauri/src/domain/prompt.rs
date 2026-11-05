//! Entidad `Prompt`: identidad y metadata. El contenido vivirá en `PromptVersion`
//! (cadena inmutable, RN-04). El dominio no conoce la persistencia.

#[derive(Debug, Clone)]
pub struct Prompt {
    pub id: i64,
    pub uuid: String,
    pub title: String,
    pub current_version_number: i64,
    pub status: PromptStatus,
    pub is_favorite: bool,
    pub use_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptStatus {
    Active,
    Trashed,
}

impl PromptStatus {
    #[must_use]
    pub fn as_db(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Trashed => "trashed",
        }
    }
}

/// Sanea el cuerpo antes de validarlo y guardarlo.
///
/// Elimina los caracteres de control salvo `\n` y `\t`, que son legítimos en
/// un prompt y se conservan. Además de limpiar la entrada, esto garantiza que
/// el texto indexado no pueda contener los delimitadores internos de
/// [`crate::domain::excerpt`] (U+001F / U+001E): si pudiera, un prompt
/// adversarial simularía una coincidencia de búsqueda y rompería el corte de
/// segmentos del excerpt.
///
/// Se aplica solo a escrituras nuevas; las versiones ya guardadas (RN-04,
/// inmutables) no se reescriben.
#[must_use]
pub fn sanitize_prompt_body(body: &str) -> String {
    body.chars()
        .filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\t'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::excerpt::{MATCH_BEGIN, MATCH_END};

    #[test]
    fn conserva_saltos_de_linea_y_tabulaciones() {
        assert_eq!(
            sanitize_prompt_body("uno\ndos\ttres"),
            "uno\ndos\ttres".to_string()
        );
    }

    #[test]
    fn elimina_los_delimitadores_del_excerpt() {
        // Si esto fallara, un prompt podría fingir una coincidencia de búsqueda.
        let sucio = format!("antes{MATCH_BEGIN}falso{MATCH_END}despues");
        assert_eq!(sanitize_prompt_body(&sucio), "antesfalsodespues");
    }

    #[test]
    fn elimina_caracteres_de_control_no_imprimibles() {
        assert_eq!(sanitize_prompt_body("a\u{0}b\u{7}c\u{1b}d"), "abcd");
    }

    #[test]
    fn normaliza_fin_de_linea_crlf_a_lf() {
        assert_eq!(sanitize_prompt_body("uno\r\ndos"), "uno\ndos");
    }

    #[test]
    fn deja_intacto_el_texto_normal() {
        let texto = "Escribe un prompt en español. <b>negrita</b> & símbolos";
        assert_eq!(sanitize_prompt_body(texto), texto);
    }
}
