use std::fs;
use std::path::{Path, PathBuf};

use memo_tokens::{Tokens, cpp, icon_names, kotlin, kotlin_icons, luau, parse, svg_paths};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn tokens() -> Tokens {
    parse(&fs::read_to_string(root().join("tokens.toml")).unwrap()).unwrap()
}

#[test]
fn generated_files_match_the_token_file() {
    let bless = std::env::var_os("MEMO_BLESS").is_some();
    let tokens = tokens();
    let dir = root().join("gen");
    let svgs: Vec<(&str, String)> = icon_names(&tokens)
        .into_iter()
        .map(|name| {
            let path = root().join("icons").join(format!("{name}.svg"));
            let svg = fs::read_to_string(&path)
                .unwrap_or_else(|_| panic!("tokens/icons/{name}.svg is missing"));
            (name, svg)
        })
        .collect();
    let icons = kotlin_icons(svgs.iter().map(|(name, svg)| (*name, svg_paths(svg))));
    let files = [
        ("memo_tokens.luau", luau(&tokens)),
        ("MemoTokens.kt", kotlin(&tokens)),
        ("MemoIcons.kt", icons),
        ("memo_tokens.hpp", cpp(&tokens)),
    ];
    for (file, generated) in files {
        let path = dir.join(file);
        if bless {
            fs::create_dir_all(&dir).unwrap();
            fs::write(&path, generated).unwrap();
        } else {
            let stored = fs::read_to_string(&path).unwrap_or_default();
            assert!(
                stored == generated,
                "tokens/gen/{file} is out of date; run MEMO_BLESS=1 cargo test"
            );
        }
    }
}

#[test]
fn token_groups_cover_every_value_the_protocol_sends() {
    let schema: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(root().join("../spec/schema/reply.schema.json")).unwrap(),
    )
    .unwrap();
    let tokens = tokens();
    let groups: [(&str, Vec<&str>); 5] = [
        (
            "DueStatus",
            tokens.color["status"].keys().map(String::as_str).collect(),
        ),
        (
            "Priority",
            tokens.color["priority"]
                .keys()
                .map(String::as_str)
                .collect(),
        ),
        (
            "Action",
            tokens.icon["action"].keys().map(String::as_str).collect(),
        ),
        (
            "Sort",
            tokens.icon["sort"].keys().map(String::as_str).collect(),
        ),
        (
            "Kind",
            tokens.icon["kind"].keys().map(String::as_str).collect(),
        ),
    ];
    for (definition, mut actual) in groups {
        let mut expected: Vec<&str> = schema["$defs"][definition]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap())
            .collect();
        expected.sort_unstable();
        actual.sort_unstable();
        assert_eq!(actual, expected, "token keys for {definition}");
    }
}

#[test]
fn unknown_colour_roles_are_rejected() {
    let error = parse("[color.status]\noverdue = \"red\"\n[icon]\n[size]\n").unwrap_err();
    assert!(
        error.to_string().contains("unknown colour role \"red\""),
        "{error}"
    );
}
