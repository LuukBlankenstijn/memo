use std::fs;
use std::path::Path;

use jiff::civil::Time;

use crate::error::{Error, Result};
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

fn write(dir: &Path, fields: &[&str], key: &str, value: &str) -> Result<()> {
    let mut document = read(dir)?;
    document.front.set(key, Some(value.to_string()));
    let mut text = document.front.render(fields);
    text.push_str(&document.body);
    write_atomic(&dir.join(FILE), &text)?;
    let entries = fs::read_dir(dir).map_err(Error::io(dir))?;
    for entry in entries.filter_map(|entry| entry.ok()) {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(CONFLICT_PREFIX) && name.ends_with(".md") {
            match fs::remove_file(entry.path()) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(Error::io(&entry.path())(error));
                }
                _ => {}
            }
        }
    }
    Ok(())
}

pub fn reminder_time(root: &Path) -> Result<Time> {
    Ok(read(root)?
        .front
        .get("reminder_time")
        .and_then(|value| parse_time(&value))
        .unwrap_or(DEFAULT_REMINDER_TIME))
}

pub fn set_reminder_time(root: &Path, time: Time) -> Result<()> {
    write(root, GLOBAL_FIELDS, "reminder_time", &format_time(time))
}

pub fn sort(workspace_dir: &Path) -> Result<Sort> {
    Ok(read(workspace_dir)?
        .front
        .get("sort")
        .and_then(|value| parse_sort(&value))
        .unwrap_or_default())
}

pub fn set_sort(workspace_dir: &Path, sort: Sort) -> Result<()> {
    write(workspace_dir, WORKSPACE_FIELDS, "sort", sort_name(sort))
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
}
