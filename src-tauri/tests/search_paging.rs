//! Test de integración de la paginación de búsqueda (CU-03).
//!
//! `has_more` se calculaba comparando `hits.len() == limit`, lo que da `true`
//! también cuando hay exactamente `limit` resultados y no hay página
//! siguiente: la UI ofrecería "cargar más" para siempre. Estos tests fijan el
//! patrón correcto (pedir `limit + 1` y descartar el excedente).

use std::sync::Arc;

use promptvault_lib::dto::{
    CaptureSource, CreateCategoryInput, CreatePromptInput, IdString, SearchQuery,
};
use promptvault_lib::infrastructure::clock::SystemClock;
use promptvault_lib::infrastructure::db::Database;
use promptvault_lib::infrastructure::migrator;
use promptvault_lib::services::{CategoryService, PromptWriter, SearchService};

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

async fn sembrar(writer: &PromptWriter, cuantos: usize) {
    for indice in 0..cuantos {
        writer
            .create(CreatePromptInput {
                title: Some(format!("Común {indice}")),
                body: format!("cuerpo común número {indice}"),
                tags: Vec::new(),
                category_id: None,
                source: CaptureSource::Editor,
            })
            .await
            .expect("crear prompt de prueba");
    }
}

async fn buscar(search: &SearchService, limit: usize, offset: usize) -> (usize, bool, Vec<String>) {
    let resultado = search
        .search(SearchQuery {
            text: Some("común".to_string()),
            limit: Some(IdString(limit.to_string())),
            offset: Some(IdString(offset.to_string())),
        })
        .await
        .expect("la búsqueda no debe fallar");
    let titulos = resultado.items.iter().map(|h| h.title.clone()).collect();
    (resultado.items.len(), resultado.has_more, titulos)
}

#[tokio::test]
async fn has_more_es_falso_cuando_llega_exactamente_el_limite() {
    // El caso que el `==` viejo reportaba mal: hay 3 y pides 3.
    let (writer, search, _dir) = servicios().await;
    sembrar(&writer, 3).await;

    let (items, has_more, _) = buscar(&search, 3, 0).await;

    assert_eq!(items, 3);
    assert!(!has_more, "sin resultados extra no hay página siguiente");
}

#[tokio::test]
async fn has_more_es_verdadero_cuando_hay_un_resultado_mas() {
    let (writer, search, _dir) = servicios().await;
    sembrar(&writer, 4).await;

    let (items, has_more, _) = buscar(&search, 3, 0).await;

    assert_eq!(items, 3, "nunca se devuelven más de `limit`");
    assert!(has_more, "con 4 filas y limit 3 hay página siguiente");
}

#[tokio::test]
async fn la_ultima_pagina_no_ofrece_mas() {
    let (writer, search, _dir) = servicios().await;
    sembrar(&writer, 4).await;

    let (items, has_more, titulos) = buscar(&search, 3, 3).await;

    assert_eq!(items, 1);
    assert!(!has_more, "la última página no ofrece cargar más");
    // No se fija qué prompt cae aquí: con `updated_at` empatados el desempate
    // del ranking depende del plan de FTS. Lo que el contrato garantiza es el
    // conteo y que la página termina.
    assert_eq!(titulos.len(), 1);
    assert!(
        titulos[0].starts_with("Común "),
        "devuelve un prompt del lote sembrado, se obtuvo: {titulos:?}"
    );
}

#[tokio::test]
async fn las_paginas_no_se_solapan() {
    let (writer, search, _dir) = servicios().await;
    sembrar(&writer, 4).await;

    let (_, _, primera) = buscar(&search, 3, 0).await;
    let (_, _, segunda) = buscar(&search, 3, 3).await;

    assert_eq!(primera.len(), 3);
    assert_eq!(segunda.len(), 1);
    // Nota: esto supone que el ORDER BY es estable entre las dos consultas.
    // Con `bm25(...) , updated_at DESC` y datos sembrados en milisegundos
    // distintos lo es. Si algún día se rompe, el síntoma para el usuario es
    // justo este: un prompt repetido entre páginas.
    for titulo in &segunda {
        assert!(
            !primera.contains(titulo),
            "'{titulo}' aparece en ambas páginas: se solapan"
        );
    }
}

/// `AND`, `OR` y `NOT` en mayúsculas sobrevivían al saneado y FTS5 los leía
/// como operadores: `"NOT"` o `"común OR"` terminaban en `fts5: syntax error`
/// y la UI mostraba un error de almacenamiento en lugar de resultados.
#[tokio::test]
async fn las_palabras_reservadas_de_fts5_no_rompen_la_busqueda() {
    let (writer, search, _dir) = servicios().await;
    sembrar(&writer, 1).await;

    for texto in [
        "NOT",
        "OR",
        "AND",
        "NEAR",
        "común NOT",
        "común OR",
        "AND común",
    ] {
        let resultado = search
            .search(SearchQuery {
                text: Some(texto.to_string()),
                limit: None,
                offset: None,
            })
            .await;
        assert!(
            resultado.is_ok(),
            "'{texto}' rompió la búsqueda: {resultado:?}"
        );
    }

    // Y se buscan como texto: "común AND" exige ambos términos, no un operador.
    let con_and = search
        .search(SearchQuery {
            text: Some("común AND".to_string()),
            limit: None,
            offset: None,
        })
        .await
        .expect("buscar");
    assert!(
        con_and.items.is_empty(),
        "'AND' es un término más, no un operador"
    );
}

/// Guardados simultáneos con categoría: la transacción lee la categoría antes
/// de escribir. Diferida, en WAL fallaba al instante con `SQLITE_BUSY_SNAPSHOT`
/// (sin respetar `busy_timeout`) en cuanto otro guardado confirmaba en medio.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn guardados_concurrentes_con_categoria_no_fallan() {
    let (writer, _search, _dir) = servicios().await;
    let categorias = CategoryService::new(writer.db().clone(), Arc::new(SystemClock));
    let categoria = categorias
        .create(CreateCategoryInput {
            name: "Concurrente".to_string(),
            parent_id: None,
        })
        .await
        .expect("crear categoría");

    let writer = Arc::new(writer);
    let tareas: Vec<_> = (0..16)
        .map(|indice| {
            let writer = Arc::clone(&writer);
            let categoria_id = categoria.id.clone();
            tokio::spawn(async move {
                writer
                    .create(CreatePromptInput {
                        title: None,
                        body: format!("guardado concurrente {indice}"),
                        tags: vec!["compartido".to_string(), format!("propio-{indice}")],
                        category_id: Some(categoria_id),
                        source: CaptureSource::Editor,
                    })
                    .await
            })
        })
        .collect();

    for tarea in tareas {
        let resultado = tarea.await.expect("la tarea no debe abortar");
        assert!(
            resultado.is_ok(),
            "guardado concurrente falló: {resultado:?}"
        );
    }

    let compartido: (i64, i64) =
        sqlx::query_as("SELECT COUNT(*), MAX(usage_count) FROM tag WHERE name = 'compartido'")
            .fetch_one(writer.db().pool())
            .await
            .expect("leer tag compartido");
    assert_eq!(
        compartido,
        (1, 16),
        "un solo tag, contado por los 16 guardados"
    );
}
