//! Fragmentos del resultado de búsqueda, **sin HTML** (D-09).
//!
//! `snippet()` de FTS5 marca cada coincidencia con los delimitadores que se le
//! pasen. Antes se usaban `<mark>`/`</mark>` y el resultado se renderizaba con
//! `{@html}` en el frontend: eso convertía el cuerpo del prompt —texto del
//! usuario, sin sanear— en HTML ejecutable (XSS almacenado).
//!
//! Ahora los delimitadores son caracteres de control que nadie puede escribir
//! en un prompt (`domain::prompt::sanitize_prompt_body` los elimina), así que
//! el corte de segmentos es inequívoco y el texto viaja plano por el IPC. El
//! frontend marca cada coincidencia con `<mark>` sobre texto escapado por
//! Svelte; no hace falta `{@html}` en ninguna parte.

/// Inicio de una coincidencia: U+001F (UNIT SEPARATOR).
pub const MATCH_BEGIN: char = '\u{1f}';
/// Fin de una coincidencia: U+001E (RECORD SEPARATOR).
pub const MATCH_END: char = '\u{1e}';
/// Relleno que FTS5 inserta al recortar la ventana del snippet.
pub const ELLIPSIS: &str = "\u{2026}";

/// Fragmento contiguo del excerpt, con su condición de coincidencia.
///
/// Viaja al frontend como `text` + `matched`, nunca como marcado: el tipo hace
/// imposible reintroducir una vía de HTML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextSegment {
    /// Texto plano. Puede contener cualquier carácter, incluido `<`, `&` o
    /// `<script>`: el consumidor debe renderizarlo escapando.
    pub text: String,
    /// `true` si el fragmento cae dentro de una coincidencia.
    pub matched: bool,
}

/// Convierte el snippet marcado por FTS5 en segmentos planos.
///
/// Es defensivo a propósito: si un delimitador queda sin pareja (no debería
/// ocurrir con el saneado del cuerpo) se cierra el segmento al final en vez de
/// perder texto o entrar en un bucle infinito.
#[must_use]
pub fn to_segments(marked: &str) -> Vec<TextSegment> {
    let mut segments: Vec<TextSegment> = Vec::new();
    let mut buffer = String::new();
    let mut matched = false;

    for ch in marked.chars() {
        if matched {
            if ch == MATCH_END {
                push(&mut segments, &mut buffer, true);
                matched = false;
            } else {
                buffer.push(ch);
            }
        } else if ch == MATCH_BEGIN {
            push(&mut segments, &mut buffer, false);
            matched = true;
        } else {
            buffer.push(ch);
        }
    }

    // Cierra el segmento abierto (incluye el caso de un MATCH_BEGIN sin cierre).
    push(&mut segments, &mut buffer, matched);
    segments
}

/// Acumula el buffer en un segmento y lo vacía. Los fragmentos vacíos se
/// descartan para que el frontend no renderice nodos de texto inútiles.
fn push(segments: &mut Vec<TextSegment>, buffer: &mut String, matched: bool) {
    if buffer.is_empty() {
        return;
    }
    segments.push(TextSegment {
        text: std::mem::take(buffer),
        matched,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separa_texto_de_coincidencia() {
        let marked = format!("el cuerpo {MATCH_BEGIN}hola{MATCH_END} mundo");
        assert_eq!(
            to_segments(&marked),
            vec![
                TextSegment {
                    text: "el cuerpo ".to_string(),
                    matched: false
                },
                TextSegment {
                    text: "hola".to_string(),
                    matched: true
                },
                TextSegment {
                    text: " mundo".to_string(),
                    matched: false
                },
            ]
        );
    }

    #[test]
    fn admite_varias_coincidencias() {
        let marked = format!("{MATCH_BEGIN}a{MATCH_END} y {MATCH_BEGIN}b{MATCH_END}");
        assert_eq!(
            to_segments(&marked),
            vec![
                TextSegment {
                    text: "a".to_string(),
                    matched: true
                },
                TextSegment {
                    text: " y ".to_string(),
                    matched: false
                },
                TextSegment {
                    text: "b".to_string(),
                    matched: true
                },
            ]
        );
    }

    #[test]
    fn sin_delimitadores_devuelve_un_solo_segmento() {
        assert_eq!(
            to_segments("texto plano"),
            vec![TextSegment {
                text: "texto plano".to_string(),
                matched: false
            }]
        );
    }

    #[test]
    fn entrada_vacia_devuelve_lista_vacia() {
        assert!(to_segments("").is_empty());
    }

    /// El texto del prompt puede contener HTML: debe viajar como texto plano,
    /// sin interpretar ni descartar. Es el test que fija el cierre del XSS.
    #[test]
    fn preserva_html_del_usuario_como_texto_plano() {
        let marcado = format!("antes <script>alert(1)</script> {MATCH_BEGIN}alert{MATCH_END}");
        let segmentos = to_segments(&marcado);

        // Reconstruir los segmentos debe devolver exactamente el texto original:
        // nada se escapa, se decodifica ni se pierde por el camino.
        let reconstruido: String = segmentos.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(reconstruido, "antes <script>alert(1)</script> alert");

        assert_eq!(segmentos.len(), 2);
        // `clippy::indexing_slicing` está denegado en todo el crate: se compara
        // sobre `Option` en vez de indexar.
        assert_eq!(
            segmentos.first().map(|s| (s.text.as_str(), s.matched)),
            Some(("antes <script>alert(1)</script> ", false)),
            "el markup del usuario va en el segmento sin marcar, literal"
        );
        assert_eq!(
            segmentos.get(1).map(|s| (s.text.as_str(), s.matched)),
            Some(("alert", true)),
            "solo la coincidencia va marcada"
        );
    }

    #[test]
    fn un_delimitador_sin_pareja_no_pierde_texto() {
        // El cuerpo se sanea al guardarse, así que esto no ocurre en producción:
        // el test fija que aun así el texto no se traga el resto del snippet.
        let marked = format!("pre {MATCH_BEGIN}colgado");
        assert_eq!(
            to_segments(&marked),
            vec![
                TextSegment {
                    text: "pre ".to_string(),
                    matched: false
                },
                TextSegment {
                    text: "colgado".to_string(),
                    matched: true
                },
            ]
        );
    }

    #[test]
    fn delimitadores_vacios_no_generan_segmentos() {
        let marked = format!("{MATCH_BEGIN}{MATCH_END}solo");
        assert_eq!(
            to_segments(&marked),
            vec![TextSegment {
                text: "solo".to_string(),
                matched: false
            }]
        );
    }
}
