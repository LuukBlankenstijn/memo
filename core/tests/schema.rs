use std::fs;
use std::path::Path;

use memo_core::schema;

#[test]
fn spec_schemas_match_the_core_types() {
    let bless = std::env::var_os("MEMO_BLESS").is_some();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../spec/schema");
    let schemas = [
        ("request.schema.json", schema::request()),
        ("reply.schema.json", schema::reply()),
        ("changes.schema.json", schema::changes()),
    ];
    for (file, schema) in schemas {
        let path = dir.join(file);
        let generated = serde_json::to_string_pretty(&schema).unwrap() + "\n";
        if bless {
            fs::create_dir_all(&dir).unwrap();
            fs::write(&path, generated).unwrap();
        } else {
            let stored = fs::read_to_string(&path).unwrap_or_default();
            assert!(
                stored == generated,
                "spec/schema/{file} is out of date; run MEMO_BLESS=1 cargo test"
            );
        }
    }
}
