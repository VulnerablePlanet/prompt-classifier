//! Test de integración de la paginación de búsqueda (CU-03).
//!
//! `has_more` se calculaba comparando `hits.len() == limit`, lo que da `true`
//! también cuando hay exactamente `limit` resultados y no hay página
//! siguiente: la UI ofrecería "cargar más" para siempre. Estos tests fijan el
//! patrón correcto (pedir `limit + 1` y descartar el excedente).

use std::sync::Arc;

use promptvault_lib::dto::{CaptureSource, CreatePromptInput, IdString, SearchQuery};
use promptvault_lib::infrastructure::clock::SystemClock;
use promptvault_lib::infrastructure::db::Database;
use promptvault_lib::infrastructure::migrator;
use promptvault_lib::services::{PromptWriter, SearchService};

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
