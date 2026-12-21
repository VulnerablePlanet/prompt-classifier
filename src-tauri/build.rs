// Genera `generated_migrations.rs` a partir de migrations/*.sql y embebe los
// atributos de plataforma de Tauri (manifiesto de Common-Controls v6 en Windows).
//
// Embebe el SQL y su sha256, de modo que:
//   - modificar un archivo ya publicado cambia su checksum y el migrador lo
//     detecta al arranque (D-20, requisito 2),
//   - no hay mantenimiento manual de la lista de migraciones.
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;

fn main() {
    // Registra los atributos de Tauri. En Windows esto embebe el manifiesto de
    // aplicación con la dependencia de Common-Controls v6: sin ella el loader
    // carga comctl32 v5.80 y muere con STATUS_ENTRYPOINT_NOT_FOUND
    // (TaskDialogIndirect) antes de llegar a main().
    tauri_build::try_build(tauri_build::Attributes::new())
        .expect("atributos de construcción de Tauri");

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let migrations_dir = PathBuf::from("migrations");

    let mut files: Vec<PathBuf> = fs::read_dir(&migrations_dir)
        .expect("leer directorio migrations/")
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "sql"))
        .collect();
    files.sort();

    let mut source = String::new();
    source.push_str("// Generado automáticamente por build.rs — NO EDITAR.\n\n");
    source.push_str("pub struct MigrationDef {\n");
    source.push_str("    pub version: i64,\n");
    source.push_str("    pub name: &'static str,\n");
    source.push_str("    pub sql: &'static str,\n");
    source.push_str("    pub checksum: &'static str,\n");
    source.push_str("}\n\n");
    source.push_str("pub const MIGRATIONS: &[MigrationDef] = &[\n");

    for path in &files {
        let name = path
            .file_stem()
            .expect("nombre del archivo")
            .to_string_lossy()
            .into_owned();
        let version: i64 = name
            .split('_')
            .next()
            .expect("prefijo de versión")
            .parse()
            .unwrap_or_else(|_| panic!("versión inválida en {}", path.display()));

        let sql = fs::read_to_string(path).unwrap_or_else(|_| panic!("leer {}", path.display()));
        let checksum = hex::encode(Sha256::digest(sql.as_bytes()));

        source.push_str(&format!(
            "    MigrationDef {{ version: {version}, name: {name:?}, sql: {sql:?}, checksum: {checksum:?} }},\n"
        ));
        println!(
            "cargo:rerun-if-changed={}",
            path.to_string_lossy().replace('\\', "/")
        );
    }

    source.push_str("];\n");

    fs::write(out_dir.join("generated_migrations.rs"), source)
        .expect("escribir generated_migrations.rs");

    println!("cargo:rerun-if-changed=migrations");
    println!("cargo:rerun-if-changed=build.rs");

    // `cfg(mobile)` lo define tauri-build al compilar para Android/iOS.
    println!("cargo::rustc-check-cfg=cfg(mobile)");
}
