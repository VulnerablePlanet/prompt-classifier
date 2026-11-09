//! Test de integración del árbol de categorías (RF-03, RN-10).
//!
//! Verifica que `CategoryService` mantiene la unicidad entre hermanos y el
//! camino materializado correcto en SQLite real (D-23).

use std::sync::Arc;

use promptvault_lib::dto::{CreateCategoryInput, IdString};
use promptvault_lib::infrastructure::clock::SystemClock;
use promptvault_lib::infrastructure::db::Database;
use promptvault_lib::infrastructure::migrator;
use promptvault_lib::services::CategoryService;

async fn service() -> (CategoryService, tempfile::TempDir) {
    let dir = tempfile::TempDir::new().expect("crear directorio temporal");
    let db_path = dir.path().join("test.db");

    let db = Database::open(&db_path).await.expect("abrir base temporal");
    migrator::ensure_schema(db.pool(), &db_path, &SystemClock)
        .await
        .expect("migrar base temporal");

    (CategoryService::new(db, Arc::new(SystemClock)), dir)
}

#[tokio::test]
async fn create_root_and_child_builds_materialized_path() {
    let (service, _dir) = service().await;

    let root = service
        .create(CreateCategoryInput {
            name: "Escritura".to_string(),
            parent_id: None,
        })
        .await
        .expect("crear raíz");

    // D-10: la raíz también lleva su id; si no, los hijos de raíces distintas
    // serían indistinguibles.
    assert_eq!(root.path, format!("/{}/", root.id.0));
    assert!(root.parent_id.is_none());

    let child = service
        .create(CreateCategoryInput {
            name: "Emails".to_string(),
            parent_id: Some(IdString(root.id.0.clone())),
        })
        .await
        .expect("crear hija");

    // El camino materializado incluye el de la raíz y el id de la hija (D-10).
    assert_eq!(child.path, format!("/{}/{}/", root.id.0, child.id.0));
    assert_eq!(child.parent_id.unwrap().0, root.id.0);
}

#[tokio::test]
async fn create_duplicate_sibling_is_rejected() {
    let (service, _dir) = service().await;

    service
        .create(CreateCategoryInput {
            name: "Marketing".to_string(),
            parent_id: None,
        })
        .await
        .expect("crear primera raíz");

    // RN-10: no puede haber dos hermanos con el mismo nombre.
    let outcome = service
        .create(CreateCategoryInput {
            name: "marketing".to_string(), // distinta capitalización
            parent_id: None,
        })
        .await;

    assert!(outcome.is_err(), "debe rechazar hermano duplicado");
    let error = outcome.expect_err("error de conflicto");
    assert_eq!(error.kind, promptvault_lib::errors::ErrorKind::Conflict);
    assert_eq!(error.code, "category.duplicate");

    // Y la base sigue teniendo una sola categoría.
    let listed = service.list().await.expect("listar");
    assert_eq!(listed.len(), 1, "no se insertó el duplicado");
}

#[tokio::test]
async fn same_name_in_different_branches_is_allowed() {
    let (service, _dir) = service().await;

    let writing = service
        .create(CreateCategoryInput {
            name: "Escritura".to_string(),
            parent_id: None,
        })
        .await
        .expect("crear rama Escritura");

    let coding = service
        .create(CreateCategoryInput {
            name: "Código".to_string(),
            parent_id: None,
        })
        .await
        .expect("crear rama Código");

    // "General" puede existir bajo ambas ramas: no son hermanas.
    service
        .create(CreateCategoryInput {
            name: "General".to_string(),
            parent_id: Some(IdString(writing.id.0.clone())),
        })
        .await
        .expect("crear General bajo Escritura");

    service
        .create(CreateCategoryInput {
            name: "General".to_string(),
            parent_id: Some(IdString(coding.id.0.clone())),
        })
        .await
        .expect("crear General bajo Código");

    let listed = service.list().await.expect("listar");
    assert_eq!(listed.len(), 4, "2 raíces + 2 hijas 'General'");
}

#[tokio::test]
async fn create_with_missing_parent_is_rejected() {
    let (service, _dir) = service().await;

    let outcome = service
        .create(CreateCategoryInput {
            name: "Huérfana".to_string(),
            parent_id: Some(IdString("9999".to_string())),
        })
        .await;

    assert!(outcome.is_err());
    let error = outcome.expect_err("error de no encontrado");
    assert_eq!(error.code, "category.parent.not_found");
}

/// Dos raíces son "hermanas" (RN-10) aunque `parent_id` sea NULL. Antes solo
/// lo comprobaba el servicio (leer y luego insertar, sin lock): dos altas
/// simultáneas pasaban ambas el chequeo. Ahora la tx es `BEGIN IMMEDIATE` y
/// la base tiene además un índice único parcial para las raíces.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn raices_duplicadas_concurrentes_crean_una_sola() {
    let (service, _dir) = service().await;
    let service = Arc::new(service);

    let tareas: Vec<_> = (0..8)
        .map(|indice| {
            let service = Arc::clone(&service);
            tokio::spawn(async move {
                service
                    .create(CreateCategoryInput {
                        // Alterna capitalización: NOCASE las iguala.
                        name: if indice % 2 == 0 { "Ideas" } else { "IDEAS" }.to_string(),
                        parent_id: None,
                    })
                    .await
            })
        })
        .collect();

    let mut creadas = 0;
    for tarea in tareas {
        match tarea.await.expect("la tarea no debe abortar") {
            Ok(_) => creadas += 1,
            Err(error) => assert_eq!(error.code, "category.duplicate", "{error:?}"),
        }
    }
    assert_eq!(creadas, 1, "solo una de las altas simultáneas puede ganar");
}

/// Con varias raíces, `list()` (ordenado por `path`) debe dejar cada subárbol
/// junto a su raíz. Con raíces en `/` salían todas las raíces primero y los
/// hijos después, sin forma de saber de cuál colgaban.
#[tokio::test]
async fn list_agrupa_cada_subarbol_bajo_su_raiz() {
    let (service, _dir) = service().await;

    let mut ids = Vec::new();
    for (nombre, padre) in [("A", None), ("B", None), ("A1", Some(0)), ("B1", Some(1))] {
        let creada = service
            .create(CreateCategoryInput {
                name: nombre.to_string(),
                parent_id: padre
                    .map(|indice: usize| IdString(ids.get(indice).cloned().expect("padre"))),
            })
            .await
            .expect("crear categoría");
        ids.push(creada.id.0);
    }

    let nombres: Vec<String> = service
        .list()
        .await
        .expect("listar")
        .into_iter()
        .map(|categoria| categoria.name)
        .collect();
    assert_eq!(nombres, ["A", "A1", "B", "B1"]);
}
