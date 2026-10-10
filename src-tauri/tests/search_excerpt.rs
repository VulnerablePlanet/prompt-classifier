//! Test de integración del excerpt de búsqueda (D-09, cierre del XSS).
//!
//! El excerpt llegaba antes como `String` con `<mark>` incrustado y el frontend
//! lo pintaba con `{@html}`. Eso convertía el cuerpo del prompt —texto del
//! usuario, sin sanear— en HTML ejecutable. Estos tests fijan el ciclo nuevo
//! completo contra SQLite real (D-23):
//!
//! 1. el markup del usuario vuelve como TEXTO, sin interpretar ni escapar,
//! 2. la coincidencia se marca con segmentos, no con marcado,
//! 3. los delimitadores internos no pueden inyectarse desde el cuerpo.

use std::sync::Arc;

use promptvault_lib::dto::{CaptureSource, CreatePromptInput, ExcerptSegment, SearchQuery};
use promptvault_lib::infrastructure::clock::SystemClock;
use promptvault_lib::infrastructure::db::Database;
use promptvault_lib::infrastructure::migrator;
use promptvault_lib::services::{PromptWriter, SearchService};

/// Abre una base temporal real, la migra y devuelve escritura + búsqueda.
async fn servicios() -> (PromptWriter, SearchService, tempfile::TempDir) {
    let dir = tempfile::TempDir::new().expect("crear directorio temporal");
    let db_path = dir.path().join("test.db");

    let db = Database::open(&db_path).await.expect("abrir base temporal");
    migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect("migrar base temporal");

    (
        PromptWriter::new(db.clone(), Arc::new(SystemClock)),
        SearchService::new(db),
        dir,
    )
}

fn cuerpo(body: &str) -> CreatePromptInput {
    CreatePromptInput {
        title: None,
        body: body.to_string(),
        tags: Vec::new(),
        category_id: None,
        source: CaptureSource::Editor,
    }
}

async fn buscar(search: &SearchService, texto: &str) -> Vec<ExcerptSegment> {
    let resultado = search
        .search(SearchQuery {
            text: Some(texto.to_string()),
            limit: None,
            offset: None,
        })
        .await
        .expect("la búsqueda no debe fallar");
    let items = resultado.items;
    assert_eq!(items.len(), 1, "se esperaba exactamente un resultado");
    items
        .into_iter()
        .next()
        .expect("resultado no vacío")
        .excerpt
}

fn texto_plano(excerpt: &[ExcerptSegment]) -> String {
    excerpt.iter().map(|s| s.text.as_str()).collect()
}

#[tokio::test]
async fn el_markup_del_usuario_vuelve_como_texto_plano() {
    let (writer, search, _dir) = servicios().await;

    writer
        .create(cuerpo("antes <script>alert(1)</script> hola mundo"))
        .await
        .expect("crear prompt");

    let excerpt = buscar(&search, "hola").await;
    let texto = texto_plano(&excerpt);

    // El marcado del usuario NO se escapa ni se descarta: viaja intacto y el
    // frontend lo escapa al renderizar. Perderlo o pre-escaparlo sería un bug.
    assert!(
        texto.contains("<script>alert(1)</script>"),
        "el markup debe viajar como texto plano, se obtuvo: {texto:?}"
    );
    assert!(texto.contains("hola"));
}

#[tokio::test]
async fn la_coincidencia_se_marca_con_segmentos() {
    let (writer, search, _dir) = servicios().await;

    writer
        .create(cuerpo("antes <script>alert(1)</script> hola mundo"))
        .await
        .expect("crear prompt");

    let excerpt = buscar(&search, "hola").await;
    let marcados: Vec<&str> = excerpt
        .iter()
        .filter(|s| s.matched)
        .map(|s| s.text.as_str())
        .collect();

    assert_eq!(marcados, vec!["hola"], "solo 'hola' va marcado");
}

#[tokio::test]
async fn un_prompt_no_puede_inyectar_los_delimitadores_del_excerpt() {
    let (writer, search, _dir) = servicios().await;

    // Intento de fabricar una coincidencia (y, antes del saneado, marcado)
    // escribiendo a mano los delimitadores que usa `snippet()`.
    writer
        .create(cuerpo("inocuo \u{1f}segun\u{1e}do al final"))
        .await
        .expect("crear prompt");

    let excerpt = buscar(&search, "inocuo").await;
    let texto = texto_plano(&excerpt);

    assert!(
        !texto.contains('\u{1f}') && !texto.contains('\u{1e}'),
        "los delimitadores no pueden venir del cuerpo del usuario: {texto:?}"
    );
    assert!(
        texto.contains("inocuo segundo al final"),
        "el texto queda contiguo tras el saneado, se obtuvo: {texto:?}"
    );
}

#[tokio::test]
async fn los_delimitadores_se_conservan_dentro_de_los_segmentos() {
    let (writer, search, _dir) = servicios().await;

    writer
        .create(cuerpo("principio <b>resaltado</b> fin"))
        .await
        .expect("crear prompt");

    let excerpt = buscar(&search, "resaltado").await;

    for segmento in &excerpt {
        assert!(
            !segmento.text.contains('\u{1f}') && !segmento.text.contains('\u{1e}'),
            "ningún segmento debe filtrar un delimitador crudo: {:?}",
            segmento.text
        );
    }
    assert!(
        texto_plano(&excerpt).contains("<b>resaltado</b>"),
        "el HTML del usuario se conserva literal"
    );
}
