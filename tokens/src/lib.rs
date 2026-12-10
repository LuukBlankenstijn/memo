use std::fmt::Write;

use indexmap::IndexMap;
use serde::Deserialize;

pub const ROLES: [&str; 21] = [
    "primary",
    "on_primary",
    "primary_container",
    "on_primary_container",
    "secondary",
    "on_secondary",
    "secondary_container",
    "on_secondary_container",
    "tertiary",
    "on_tertiary",
    "tertiary_container",
    "on_tertiary_container",
    "error",
    "on_error",
    "error_container",
    "on_error_container",
    "surface",
    "on_surface",
    "surface_container",
    "on_surface_variant",
    "outline_variant",
];

pub type Groups<T> = IndexMap<String, IndexMap<String, T>>;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tokens {
    pub color: Groups<Role>,
    pub icon: Groups<String>,
    pub size: Groups<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(try_from = "String")]
pub struct Role(String);

impl Role {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Role {
    type Error = String;

    fn try_from(name: String) -> Result<Self, String> {
        if ROLES.contains(&name.as_str()) {
            Ok(Role(name))
        } else {
            Err(format!("unknown colour role \"{name}\""))
        }
    }
}

pub fn parse(source: &str) -> Result<Tokens, toml::de::Error> {
    toml::from_str(source)
}

const LUAU_KEYWORDS: [&str; 21] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "if", "in", "local",
    "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

const KOTLIN_KEYWORDS: [&str; 28] = [
    "as",
    "break",
    "class",
    "continue",
    "do",
    "else",
    "false",
    "for",
    "fun",
    "if",
    "in",
    "interface",
    "is",
    "null",
    "object",
    "package",
    "return",
    "super",
    "this",
    "throw",
    "true",
    "try",
    "typealias",
    "typeof",
    "val",
    "var",
    "when",
    "while",
];

const CPP_KEYWORDS: [&str; 92] = [
    "alignas",
    "alignof",
    "and",
    "and_eq",
    "asm",
    "auto",
    "bitand",
    "bitor",
    "bool",
    "break",
    "case",
    "catch",
    "char",
    "char8_t",
    "char16_t",
    "char32_t",
    "class",
    "compl",
    "concept",
    "const",
    "consteval",
    "constexpr",
    "constinit",
    "const_cast",
    "continue",
    "co_await",
    "co_return",
    "co_yield",
    "decltype",
    "default",
    "delete",
    "do",
    "double",
    "dynamic_cast",
    "else",
    "enum",
    "explicit",
    "export",
    "extern",
    "false",
    "float",
    "for",
    "friend",
    "goto",
    "if",
    "inline",
    "int",
    "long",
    "mutable",
    "namespace",
    "new",
    "noexcept",
    "not",
    "not_eq",
    "nullptr",
    "operator",
    "or",
    "or_eq",
    "private",
    "protected",
    "public",
    "register",
    "reinterpret_cast",
    "requires",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "static_assert",
    "static_cast",
    "struct",
    "switch",
    "template",
    "this",
    "thread_local",
    "throw",
    "true",
    "try",
    "typedef",
    "typeid",
    "typename",
    "union",
    "unsigned",
    "using",
    "virtual",
    "void",
    "volatile",
    "wchar_t",
    "while",
    "xor",
    "xor_eq",
];

fn pascal(name: &str) -> String {
    name.split('_')
        .map(|word| {
            let mut chars = word.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect::<String>())
                .unwrap_or_default()
        })
        .collect()
}

fn camel(name: &str) -> String {
    let pascal = pascal(name);
    let mut chars = pascal.chars();
    chars
        .next()
        .map(|first| first.to_lowercase().chain(chars).collect())
        .unwrap_or_default()
}

fn luau_key(name: &str) -> String {
    if LUAU_KEYWORDS.contains(&name) {
        format!("[\"{name}\"]")
    } else {
        name.to_string()
    }
}

fn kotlin_name(name: &str) -> String {
    let name = camel(name);
    if KOTLIN_KEYWORDS.contains(&name.as_str()) {
        format!("`{name}`")
    } else {
        name
    }
}

fn cpp_name(name: &str) -> String {
    if CPP_KEYWORDS.contains(&name) {
        format!("{name}_")
    } else {
        name.to_string()
    }
}

fn luau_section<T>(out: &mut String, name: &str, groups: &Groups<T>, value: impl Fn(&T) -> String) {
    writeln!(out, "  {} = {{", luau_key(name)).unwrap();
    for (group, entries) in groups {
        writeln!(out, "    {} = {{", luau_key(group)).unwrap();
        for (key, entry) in entries {
            writeln!(out, "      {} = {},", luau_key(key), value(entry)).unwrap();
        }
        out.push_str("    },\n");
    }
    out.push_str("  },\n");
}

pub fn luau(tokens: &Tokens) -> String {
    let mut out = String::from("return {\n");
    luau_section(&mut out, "color", &tokens.color, |role| {
        format!("\"{}\"", role.0)
    });
    luau_section(&mut out, "icon", &tokens.icon, |icon| format!("\"{icon}\""));
    luau_section(&mut out, "size", &tokens.size, u32::to_string);
    out.push_str("}\n");
    out
}

fn kotlin_section<T>(
    out: &mut String,
    name: &str,
    groups: &Groups<T>,
    declaration: &str,
    value: impl Fn(&T) -> String,
) {
    writeln!(out, "    object {} {{", pascal(name)).unwrap();
    for (group, entries) in groups {
        writeln!(out, "        object {} {{", pascal(group)).unwrap();
        for (key, entry) in entries {
            writeln!(
                out,
                "            {declaration} {} = {}",
                kotlin_name(key),
                value(entry)
            )
            .unwrap();
        }
        out.push_str("        }\n");
    }
    out.push_str("    }\n");
}

pub fn kotlin(tokens: &Tokens) -> String {
    let mut out = String::from("package memo.tokens\n\nenum class ColorRole {\n");
    for role in ROLES {
        writeln!(out, "    {},", pascal(role)).unwrap();
    }
    out.push_str("}\n\nobject Tokens {\n");
    kotlin_section(&mut out, "color", &tokens.color, "val", |role| {
        format!("ColorRole.{}", pascal(&role.0))
    });
    kotlin_section(&mut out, "icon", &tokens.icon, "const val", |icon| {
        format!("\"{icon}\"")
    });
    kotlin_section(&mut out, "size", &tokens.size, "const val", u32::to_string);
    out.push_str("}\n");
    out
}

pub fn icon_names(tokens: &Tokens) -> Vec<&str> {
    let mut names: Vec<&str> = tokens
        .icon
        .values()
        .flat_map(|group| group.values().map(String::as_str))
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

pub fn svg_paths(svg: &str) -> Vec<&str> {
    svg.split("<path")
        .skip(1)
        .filter(|element| !element.contains("stroke=\"none\""))
        .filter_map(|element| element.split_once("d=\"")?.1.split_once('"'))
        .map(|(path, _)| path)
        .collect()
}

pub fn kotlin_icons<'a>(icons: impl IntoIterator<Item = (&'a str, Vec<&'a str>)>) -> String {
    let mut out = String::from(
        "package memo.tokens\n\nobject MemoIcons {\n    val paths: Map<String, List<String>> = mapOf(\n",
    );
    for (name, paths) in icons {
        let paths: Vec<String> = paths.iter().map(|path| format!("\"{path}\"")).collect();
        writeln!(out, "        \"{name}\" to listOf({}),", paths.join(", ")).unwrap();
    }
    out.push_str("    )\n}\n");
    out
}

fn cpp_section<T>(
    out: &mut String,
    name: &str,
    groups: &Groups<T>,
    kind: &str,
    value: impl Fn(&T) -> String,
) {
    for (group, entries) in groups {
        writeln!(
            out,
            "\nnamespace {}::{} {{",
            cpp_name(name),
            cpp_name(group)
        )
        .unwrap();
        for (key, entry) in entries {
            writeln!(
                out,
                "inline constexpr {kind} {} = {};",
                cpp_name(key),
                value(entry)
            )
            .unwrap();
        }
        out.push_str("}\n");
    }
}

pub fn cpp(tokens: &Tokens) -> String {
    let mut out = String::from(
        "#pragma once\n\n#include <string_view>\n\nnamespace memo::tokens {\n\nenum class ColorRole {\n",
    );
    for role in ROLES {
        writeln!(out, "    {},", cpp_name(role)).unwrap();
    }
    out.push_str("};\n");
    cpp_section(&mut out, "color", &tokens.color, "ColorRole", |role| {
        format!("ColorRole::{}", cpp_name(&role.0))
    });
    cpp_section(&mut out, "icon", &tokens.icon, "std::string_view", |icon| {
        format!("\"{icon}\"")
    });
    cpp_section(&mut out, "size", &tokens.size, "int", u32::to_string);
    out.push_str("\n}\n");
    out
}
