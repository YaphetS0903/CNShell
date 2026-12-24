// Shared build-time helper for the two SQLite crates. Read the original SQL bytes
// without scanning macOS AppleDouble files or modifying the source directory.
pub fn embed_migrations() {
    use std::{collections::BTreeMap, env, fs, path::PathBuf};
    println!("cargo:rerun-if-changed=migrations");
    let mut files = BTreeMap::new();
    for entry in fs::read_dir("migrations").unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        if name.starts_with("._") || !name.ends_with(".sql") {
            continue;
        }
        let (prefix, _) = name
            .split_once('_')
            .expect("expected VERSION_description.sql");
        let version = prefix
            .parse::<i64>()
            .expect("invalid SQL migration version");
        assert!(
            files.insert(version, name).is_none(),
            "duplicate SQL migration version"
        );
    }
    assert!(!files.is_empty(), "no SQL migrations found");
    let mut source = String::from(
        "{ use sqlx::migrate::{Migration, MigrationType, Migrator}; let migrations = vec![",
    );
    for (version, name) in files {
        source.push_str(&format!(r#"{{
            let file = {name:?};
            let sql = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/migrations/", {name:?}));
            let kind = MigrationType::from_filename(file);
            let description = file.split_once('_').unwrap().1.trim_end_matches(kind.suffix()).replace('_', " ");
            Migration::new({version}, description.into(), kind, sql.into(), sql.starts_with("-- no-transaction"))
        }},"#));
    }
    source.push_str("]; Migrator { migrations: migrations.into(), ..Migrator::DEFAULT } }");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("migrations.rs"),
        source,
    )
    .unwrap();
}
