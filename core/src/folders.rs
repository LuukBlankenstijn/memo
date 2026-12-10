use std::collections::BTreeSet;

use crate::error::{Error, Result};

pub const SEPARATOR: char = '/';
const MAX_NAME_LENGTH: usize = 64;

pub fn name_problem(name: &str) -> Option<&'static str> {
    let length = name.chars().count();
    if length == 0 || length > MAX_NAME_LENGTH {
        return Some("must be 1 to 64 characters");
    }
    if name.trim() != name {
        return Some("has leading or trailing whitespace");
    }
    if name.starts_with(['.', '~']) {
        return Some("starts with . or ~");
    }
    if name
        .chars()
        .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
    {
        return Some("contains a character that is not allowed");
    }
    None
}

pub fn check(path: &str) -> Result<()> {
    match path.split(SEPARATOR).find_map(name_problem) {
        Some(reason) => Err(Error::InvalidArgument(format!(
            "folder {path:?}: every name {reason}"
        ))),
        None => Ok(()),
    }
}

pub fn is_valid(path: &str) -> bool {
    check(path).is_ok()
}

pub fn parent(path: &str) -> Option<&str> {
    path.rsplit_once(SEPARATOR).map(|(parent, _)| parent)
}

pub fn name(path: &str) -> &str {
    path.rsplit_once(SEPARATOR).map_or(path, |(_, name)| name)
}

pub fn is_within(path: &str, folder: &str) -> bool {
    path == folder
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with(SEPARATOR))
}

pub fn moved(path: &str, from: &str, to: &str) -> String {
    format!("{to}{}", &path[from.len()..])
}

pub fn parse_list(body: &str) -> Vec<String> {
    let mut list = Vec::new();
    for line in body.lines() {
        if let Some(path) = line.trim().strip_prefix("- ").map(str::trim)
            && is_valid(path)
            && !list.iter().any(|known: &String| known == path)
        {
            list.push(path.to_string());
        }
    }
    list
}

pub fn render_list(list: &[String]) -> String {
    list.iter().map(|path| format!("- {path}\n")).collect()
}

pub fn merge(list: &mut Vec<String>, other: Vec<String>) {
    for path in other {
        if !list.contains(&path) {
            list.push(path);
        }
    }
}

pub fn ordered<'a>(listed: &'a [String], used: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut all = BTreeSet::new();
    for path in listed.iter().map(String::as_str).chain(used) {
        let mut prefix = path;
        all.insert(prefix.to_string());
        while let Some(parent) = parent(prefix) {
            all.insert(parent.to_string());
            prefix = parent;
        }
    }
    let rank = |prefix: &str| {
        listed
            .iter()
            .position(|known| known == prefix)
            .unwrap_or(usize::MAX)
    };
    let key = |path: &str| {
        let mut end = 0;
        path.split(SEPARATOR)
            .map(|segment| {
                end += segment.len();
                let entry = (
                    rank(&path[..end]),
                    segment.to_lowercase(),
                    segment.to_string(),
                );
                end += SEPARATOR.len_utf8();
                entry
            })
            .collect::<Vec<_>>()
    };
    let mut paths: Vec<String> = all.into_iter().collect();
    paths.sort_by_cached_key(|path| key(path));
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_follow_the_workspace_name_rules_per_level() {
        assert!(is_valid("Uni/Verification"));
        assert!(!is_valid("Uni//Verification"));
        assert!(!is_valid("/Uni"));
        assert!(!is_valid("Uni/.hidden"));
        assert!(!is_valid("Uni/a:b"));
    }

    #[test]
    fn listed_order_wins_then_names_and_ancestors_are_implied() {
        let listed = vec![
            "Uni".to_string(),
            "Recipes".to_string(),
            "Uni/Verification".to_string(),
        ];
        let order = ordered(&listed, ["Work/Plans", "uni/zzz", "Uni/Algebra"]);
        assert_eq!(
            order,
            [
                "Uni",
                "Uni/Verification",
                "Uni/Algebra",
                "Recipes",
                "uni",
                "uni/zzz",
                "Work",
                "Work/Plans"
            ]
        );
    }

    #[test]
    fn the_list_keeps_valid_unique_entries() {
        let list = parse_list("- Uni\n- Uni\nnot a list\n- bad/\n-  Recipes \n");
        assert_eq!(list, ["Uni", "Recipes"]);
        assert_eq!(render_list(&list), "- Uni\n- Recipes\n");
    }

    #[test]
    fn moving_and_containment_respect_whole_names() {
        assert!(is_within("Uni/Verification", "Uni"));
        assert!(!is_within("University", "Uni"));
        assert_eq!(
            moved("Uni/Verification", "Uni", "Study"),
            "Study/Verification"
        );
        assert_eq!(parent("Uni/Verification"), Some("Uni"));
        assert_eq!(name("Uni/Verification"), "Verification");
    }
}
