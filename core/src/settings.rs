use std::fs;
use std::path::Path;

use jiff::civil::Time;

use crate::error::{Error, Result};
use crate::folders;
use crate::frontmatter::{self, Document};
use crate::store::write_atomic;
use crate::views::Sort;

const FILE: &str = "settings.md";
const CONFLICT_PREFIX: &str = "settings.sync-conflict-";
const GLOBAL_FIELDS: &[&str] = &["reminder_time"];
const WORKSPACE_FIELDS: &[&str] = &["sort"];
const DEFAULT_REMINDER_TIME: Time = Time::constant(9, 0, 0, 0);

fn read(dir: &Path) -> Result<Document> {
    let path = dir.join(FILE);
    match fs::read(&path) {
        Ok(bytes) => Ok(frontmatter::split(&String::from_utf8_lossy(&bytes))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(frontmatter::split("")),
        Err(error) => Err(Error::io(&path)(error)),
    }
}

fn write(dir: &Path, fields: &[&str], change: impl FnOnce(&mut Document)) -> Result<()> {
    let mut document = read(dir)?;
    change(&mut document);
    let mut text = document.front.render(fields);
    text.push_str(&document.body);
    write_atomic(&dir.join(FILE), &text)?;
    for copy in conflict_copies(dir)? {
        match fs::remove_file(&copy) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(Error::io(&copy)(error));
            }
            _ => {}
        }
    }
    Ok(())
}

fn conflict_copies(dir: &Path) -> Result<Vec<std::path::PathBuf>> {
    let entries = fs::read_dir(dir).map_err(Error::io(dir))?;
    Ok(entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with(CONFLICT_PREFIX) && name.ends_with(".md")
        })
        .map(|entry| entry.path())
        .collect())
}

pub fn folders(workspace_dir: &Path) -> Result<Vec<String>> {
    let mut list = folders::parse_list(&read(workspace_dir)?.body);
    for copy in conflict_copies(workspace_dir)? {
        if let Ok(bytes) = fs::read(&copy) {
            let copy = frontmatter::split(&String::from_utf8_lossy(&bytes));
            folders::merge(&mut list, folders::parse_list(&copy.body));
        }
    }
    Ok(list)
}

pub fn set_folders(workspace_dir: &Path, list: &[String]) -> Result<()> {
    write(workspace_dir, WORKSPACE_FIELDS, |document| {
        document.body = folders::render_list(list);
    })
}

pub fn reminder_time(root: &Path) -> Result<Time> {
    Ok(read(root)?
        .front
        .get("reminder_time")
        .and_then(|value| parse_time(&value))
        .unwrap_or(DEFAULT_REMINDER_TIME))
}

pub fn set_reminder_time(root: &Path, time: Time) -> Result<()> {
    write(root, GLOBAL_FIELDS, |document| {
        document.front.set("reminder_time", Some(format_time(time)))
    })
}

pub fn sort(workspace_dir: &Path) -> Result<Sort> {
    Ok(read(workspace_dir)?
        .front
        .get("sort")
        .and_then(|value| parse_sort(&value))
        .unwrap_or_default())
}

pub fn set_sort(workspace_dir: &Path, sort: Sort) -> Result<()> {
    let list = folders(workspace_dir)?;
    write(workspace_dir, WORKSPACE_FIELDS, |document| {
        document
            .front
            .set("sort", Some(sort_name(sort).to_string()));
        document.body = folders::render_list(&list);
    })
}

pub fn parse_time(value: &str) -> Option<Time> {
    if value.len() != 5 {
        return None;
    }
    Time::strptime("%H:%M", value).ok()
}

pub fn format_time(time: Time) -> String {
    time.strftime("%H:%M").to_string()
}

fn parse_sort(value: &str) -> Option<Sort> {
    match value {
        "priority" => Some(Sort::Priority),
        "due" => Some(Sort::Due),
        "manual" => Some(Sort::Manual),
        _ => None,
    }
}

fn sort_name(sort: Sort) -> &'static str {
    match sort {
        Sort::Priority => "priority",
        Sort::Due => "due",
        Sort::Manual => "manual",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_or_missing_values_fall_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(reminder_time(dir.path()).unwrap(), DEFAULT_REMINDER_TIME);
        fs::write(
            dir.path().join(FILE),
            "---\nreminder_time: 9:00\nsort: alphabetical\n---\n",
        )
        .unwrap();
        assert_eq!(reminder_time(dir.path()).unwrap(), DEFAULT_REMINDER_TIME);
        assert_eq!(sort(dir.path()).unwrap(), Sort::Priority);
    }

    #[test]
    fn folders_from_conflict_copies_are_kept_when_settings_change() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(FILE),
            "---\nsort: due\n---\n- Uni\n- Recipes\n",
        )
        .unwrap();
        fs::write(
            dir.path()
                .join("settings.sync-conflict-20261210-101500-ABCDEF7.md"),
            "---\nsort: due\n---\n- Uni\n- Travel\n",
        )
        .unwrap();
        assert_eq!(folders(dir.path()).unwrap(), ["Uni", "Recipes", "Travel"]);
        set_sort(dir.path(), Sort::Manual).unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join(FILE)).unwrap(),
            "---\nsort: manual\n---\n- Uni\n- Recipes\n- Travel\n"
        );
        assert_eq!(conflict_copies(dir.path()).unwrap().len(), 0);
    }
}
