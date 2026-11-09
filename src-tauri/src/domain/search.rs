//! Utilidades de búsqueda del dominio (puras, testeables).

/// Sanitiza la entrada del usuario para la sintaxis MATCH de FTS5.
///
/// Solo se conservan caracteres alfanuméricos: la puntuación de FTS5 (`"`,
/// `*`, `(`, `-`, `:`, `^`) se convierte en separador. Cada término sale
/// además **entre comillas dobles**, así FTS5 lo lee como texto literal y no
/// como operador: sin ellas, `AND`, `OR` y `NOT` en mayúsculas sobrevivían al
/// filtro y una búsqueda de `"NOT"` o `"rust OR"` terminaba en
/// `fts5: syntax error`. Múltiples términos se buscan como AND implícito. Se
/// acota a [`MAX_TERMS`] términos para no inflar el plan de consulta.
///
/// `unicode61 remove_diacritics 2` (migración 0001) ya normaliza tildes en el
/// índice, así que no hace falta normalizarlas acá.
#[must_use]
pub fn sanitize_fts_match(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|char| if char.is_alphanumeric() { char } else { ' ' })
        .collect();
    cleaned
        .split_whitespace()
        .take(MAX_TERMS)
        // Seguro: el término ya no contiene `"` (no es alfanumérico).
        .map(|term| format!("\"{term}\""))
        .collect::<Vec<String>>()
        .join(" ")
}

/// Tope de términos por consulta.
pub const MAX_TERMS: usize = 8;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutraliza_operadores_de_fts5() {
        assert_eq!(
            sanitize_fts_match("rust AND (code) OR NEAR(x, y)"),
            r#""rust" "AND" "code" "OR" "NEAR" "x" "y""#
        );
    }

    #[test]
    fn palabras_reservadas_quedan_como_texto_literal() {
        assert_eq!(sanitize_fts_match("NOT"), r#""NOT""#);
        assert_eq!(sanitize_fts_match("rust OR"), r#""rust" "OR""#);
    }

    #[test]
    fn comillas_del_usuario_no_cierran_la_frase() {
        assert_eq!(sanitize_fts_match(r#"a" OR "b"#), r#""a" "OR" "b""#);
    }

    #[test]
    fn conservar_unicode_y_tildes() {
        assert_eq!(
            sanitize_fts_match("búsqueda en español"),
            r#""búsqueda" "en" "español""#
        );
    }

    #[test]
    fn acota_a_ocho_terminos() {
        let raw = "uno dos tres cuatro cinco seis siete ocho nueve diez";
        assert_eq!(sanitize_fts_match(raw).split_whitespace().count(), 8);
    }

    #[test]
    fn vacio_cuando_no_hay_terminos_utiles() {
        assert_eq!(sanitize_fts_match("!!! ??? ---"), "");
    }
}
