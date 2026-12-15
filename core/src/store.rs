use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use jiff::civil::{DateTime, Time};
use jiff::{Timestamp, ZonedDateTime};

use crate::env::Environment;
use crate::error::{Error, Result};
use crate::item::{Due, Item, Kind, Priority, ShowFrom};
use crate::mute::Mute;
use crate::views::{self, Context, Sort};
use crate::{folders, markdown, rank, settings};

const CONFLICT_MARK: &str = ".sync-conflict-";
const STALE_EDIT_DEVICE: &str = "LOCAL00";
const README: &str = include_str!("README.md");

pub struct Store {
    root: PathBuf,
    env: Box<dyn Environment>,
}

#[derive(Clone, Debug)]
pub struct ConflictCopy {
    pub item_id: String,
    pub file: String,
    pub when: Option<DateTime>,
    pub device: String,
    pub version: Item,
}

#[derive(Default)]
pub struct Loaded {
    pub items: Vec<Item>,
    pub conflicts: Vec<ConflictCopy>,
}

impl Loaded {
    pub fn has_conflict(&self, id: &str) -> bool {
        self.conflicts.iter().any(|copy| copy.item_id == id)
    }
}

impl Store {
    pub fn open(root: impl Into<PathBuf>, env: Box<dyn Environment>) -> Result<Store> {
        let root = root.into();
        fs::create_dir_all(&root).map_err(Error::io(&root))?;
        let root = fs::canonicalize(&root).map_err(Error::io(&root))?;
        let readme = root.join("README.md");
        if !readme.exists() {
            fs::write(&readme, README).ok();
        }
        Ok(Store { root, env })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn reminder_time(&self) -> Result<Time> {
        settings::reminder_time(&self.root)
    }

    pub fn set_reminder_time(&self, time: Time) -> Result<()> {
        settings::set_reminder_time(&self.root, time)
    }

    pub fn sort(&self, workspace: &str) -> Result<Sort> {
        settings::sort(&self.workspace_dir(workspace)?)
    }

    pub fn mute(&self, workspace: &str) -> Result<Mute> {
        settings::mute(&self.workspace_dir(workspace)?)
    }

    pub fn set_mute(&self, workspace: &str, mute: &Mute) -> Result<()> {
        settings::set_mute(&self.workspace_dir(workspace)?, mute)
    }

    pub fn folders(&self, workspace: &str) -> Result<Vec<String>> {
        settings::folders(&self.workspace_dir(workspace)?)
    }

    pub fn create_folder(&self, workspace: &str, path: &str) -> Result<()> {
        folders::check(path)?;
        let mut list = self.folders(workspace)?;
        let notes = self.load_all(workspace, Kind::Note)?;
        let existing = folders::ordered(
            &list,
            notes.items.iter().filter_map(|item| item.folder.as_deref()),
        );
        if existing
            .iter()
            .any(|known| known.to_lowercase() == path.to_lowercase())
        {
            return Err(Error::AlreadyExists(format!("folder {path:?}")));
        }
        self.remember_folder(workspace, &mut list, path)
    }

    fn remember_folder(&self, workspace: &str, list: &mut Vec<String>, path: &str) -> Result<()> {
        let mut chain = vec![path.to_string()];
        let mut prefix = path;
        while let Some(parent) = folders::parent(prefix) {
            chain.push(parent.to_string());
            prefix = parent;
        }
        chain.reverse();
        if chain.iter().all(|known| list.contains(known)) {
            return Ok(());
        }
        folders::merge(list, chain);
        settings::set_folders(&self.workspace_dir(workspace)?, list)
    }

    pub fn rename_folder(&self, workspace: &str, path: &str, new_path: &str) -> Result<()> {
        folders::check(path)?;
        folders::check(new_path)?;
        if new_path != path && folders::is_within(new_path, path) {
            return Err(Error::InvalidArgument(format!(
                "folder {path:?} cannot move into itself"
            )));
        }
        let list = self.folders(workspace)?;
        let notes = self.load_all(workspace, Kind::Note)?;
        let existing = folders::ordered(
            &list,
            notes.items.iter().filter_map(|item| item.folder.as_deref()),
        );
        if !existing.iter().any(|known| known == path) {
            return Err(Error::NotFound(format!("folder {path:?}")));
        }
        let taken = existing.iter().any(|known| {
            !folders::is_within(known, path) && known.to_lowercase() == new_path.to_lowercase()
        });
        if taken {
            return Err(Error::AlreadyExists(format!("folder {new_path:?}")));
        }
        let list: Vec<String> = list
            .into_iter()
            .map(|known| {
                if folders::is_within(&known, path) {
                    folders::moved(&known, path, new_path)
                } else {
                    known
                }
            })
            .collect();
        settings::set_folders(&self.workspace_dir(workspace)?, &list)?;
        for mut item in notes.items {
            if let Some(folder) = item.folder.clone()
                && folders::is_within(&folder, path)
            {
                item.set_folder(Some(folders::moved(&folder, path, new_path)));
                self.save(workspace, &item)?;
            }
        }
        Ok(())
    }

    pub fn delete_folder(&self, workspace: &str, path: &str) -> Result<()> {
        folders::check(path)?;
        let list: Vec<String> = self
            .folders(workspace)?
            .into_iter()
            .filter(|known| !folders::is_within(known, path))
            .collect();
        settings::set_folders(&self.workspace_dir(workspace)?, &list)?;
        let parent = folders::parent(path).map(str::to_string);
        for mut item in self.load_all(workspace, Kind::Note)?.items {
            if item
                .folder
                .as_deref()
                .is_some_and(|folder| folders::is_within(folder, path))
            {
                item.set_folder(parent.clone());
                self.save(workspace, &item)?;
            }
        }
        Ok(())
    }

    pub fn set_folder(&self, workspace: &str, id: &str, folder: Option<&str>) -> Result<Item> {
        if let Some(folder) = folder {
            folders::check(folder)?;
        }
        let mut item = self.load(workspace, Kind::Note, id)?;
        let mut list = self.folders(workspace)?;
        for path in item.folder.clone().iter().map(String::as_str).chain(folder) {
            self.remember_folder(workspace, &mut list, path)?;
        }
        item.set_folder(folder.map(str::to_string));
        self.save(workspace, &item)?;
        Ok(item)
    }

    pub fn set_sort(&self, workspace: &str, sort: Sort) -> Result<()> {
        settings::set_sort(&self.workspace_dir(workspace)?, sort)
    }

    pub fn now(&self) -> ZonedDateTime {
        self.env.now()
    }

    fn timestamp(&self) -> Timestamp {
        self.env.now().timestamp()
    }

    pub fn workspaces(&self) -> Result<Vec<String>> {
        list_workspaces(&self.root)
    }

    fn workspace_dir(&self, name: &str) -> Result<PathBuf> {
        check_reference("workspace", name)?;
        let dir = self.root.join(name);
        if dir.is_dir() {
            Ok(dir)
        } else {
            Err(Error::NotFound(format!("workspace {name:?}")))
        }
    }

    fn check_new_name(&self, name: &str, renaming: Option<&str>) -> Result<()> {
        if let Some(reason) = folders::name_problem(name) {
            return Err(Error::InvalidArgument(format!(
                "workspace name {name:?} {reason}"
            )));
        }
        let lower = name.to_lowercase();
        let taken = self.workspaces()?.into_iter().any(|existing| {
            existing.to_lowercase() == lower && renaming.is_none_or(|old| old != existing)
        });
        if taken {
            return Err(Error::AlreadyExists(format!("workspace {name:?}")));
        }
        Ok(())
    }

    pub fn create_workspace(&self, name: &str) -> Result<()> {
        self.check_new_name(name, None)?;
        let dir = self.root.join(name);
        for kind in [Kind::Todo, Kind::Note] {
            let sub = dir.join(kind.dir());
            fs::create_dir_all(&sub).map_err(Error::io(&sub))?;
        }
        Ok(())
    }

    pub fn rename_workspace(&self, name: &str, new_name: &str) -> Result<()> {
        let dir = self.workspace_dir(name)?;
        self.check_new_name(new_name, Some(name))?;
        let target = self.root.join(new_name);
        fs::rename(&dir, &target).map_err(Error::io(&target))
    }

    pub fn delete_workspace(&self, name: &str, force: bool) -> Result<()> {
        let dir = self.workspace_dir(name)?;
        if !force {
            for kind in [Kind::Todo, Kind::Note] {
                let loaded = self.load_all(name, kind)?;
                if !loaded.items.is_empty() || !loaded.conflicts.is_empty() {
                    return Err(Error::NotEmpty(name.to_string()));
                }
            }
        }
        fs::remove_dir_all(&dir).map_err(Error::io(&dir))
    }

    pub fn load_all(&self, workspace: &str, kind: Kind) -> Result<Loaded> {
        let dir = self.workspace_dir(workspace)?.join(kind.dir());
        let mut loaded = Loaded::default();
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(loaded),
            Err(error) => return Err(Error::io(&dir)(error)),
        };
        let mut files: Vec<(String, PathBuf)> = entries
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let name = entry.file_name().into_string().ok()?;
                let is_item = !name.starts_with(['.', '~']) && name.ends_with(".md");
                (is_item && entry.path().is_file()).then(|| (name, entry.path()))
            })
            .collect();
        files.sort();
        for (name, path) in files {
            match conflict_name(&name) {
                Some((item_id, when, device)) => {
                    let Some(version) = scanned_item(&path, kind, item_id.clone()) else {
                        continue;
                    };
                    loaded.conflicts.push(ConflictCopy {
                        item_id,
                        file: name,
                        when,
                        device,
                        version,
                    });
                }
                None => {
                    let id = name
                        .strip_suffix(".md")
                        .expect("filtered on .md")
                        .to_string();
                    loaded.items.extend(scanned_item(&path, kind, id));
                }
            }
        }
        Ok(loaded)
    }

    fn item_path(&self, workspace: &str, kind: Kind, id: &str) -> Result<PathBuf> {
        check_reference("id", id)?;
        Ok(self
            .workspace_dir(workspace)?
            .join(kind.dir())
            .join(format!("{id}.md")))
    }

    pub fn load(&self, workspace: &str, kind: Kind, id: &str) -> Result<Item> {
        let path = self.item_path(workspace, kind, id)?;
        if !path.is_file() {
            return Err(Error::NotFound(format!("{} {id:?}", kind_name(kind))));
        }
        read_item(&path, kind, id.to_string())
    }

    fn save(&self, workspace: &str, item: &Item) -> Result<()> {
        let path = self.item_path(workspace, item.kind, &item.id)?;
        write_atomic(&path, &item.render())
    }

    fn update(
        &self,
        workspace: &str,
        kind: Kind,
        id: &str,
        change: impl FnOnce(&mut Item) -> Result<()>,
    ) -> Result<Item> {
        let mut item = self.load(workspace, kind, id)?;
        change(&mut item)?;
        item.touch(self.timestamp());
        self.save(workspace, &item)?;
        Ok(item)
    }

    fn create(&self, workspace: &str, kind: Kind, fill: impl FnOnce(&mut Item)) -> Result<Item> {
        self.workspace_dir(workspace)?;
        let id = self.env.new_id();
        if self.item_path(workspace, kind, &id)?.exists() {
            return Err(Error::AlreadyExists(format!("{} {id:?}", kind_name(kind))));
        }
        let mut item = Item::new(kind, id, self.timestamp());
        fill(&mut item);
        self.save(workspace, &item)?;
        Ok(item)
    }

    pub fn add_todo(
        &self,
        workspace: &str,
        text: &str,
        details: &str,
        due: Option<Due>,
        priority: Priority,
    ) -> Result<Item> {
        check_todo_text(text)?;
        let last_rank = self
            .load_all(workspace, Kind::Todo)?
            .items
            .into_iter()
            .filter_map(|item| item.order)
            .max();
        self.create(workspace, Kind::Todo, |item| {
            item.set_todo_body(text, details);
            item.set_due(due);
            item.set_priority(priority);
            item.set_order(rank::between(last_rank.as_deref(), None));
        })
    }

    pub fn edit_todo(
        &self,
        workspace: &str,
        id: &str,
        text: Option<&str>,
        details: Option<&str>,
    ) -> Result<Item> {
        if let Some(text) = text {
            check_todo_text(text)?;
        }
        self.update(workspace, Kind::Todo, id, |item| {
            let text = text.unwrap_or(item.text()).to_string();
            let details = details.unwrap_or(item.details()).to_string();
            item.set_todo_body(&text, &details);
            Ok(())
        })
    }

    pub fn set_done(&self, workspace: &str, id: &str, done: bool) -> Result<Item> {
        self.update(workspace, Kind::Todo, id, |item| {
            item.set_done(done);
            Ok(())
        })
    }

    pub fn set_due(&self, workspace: &str, id: &str, due: Option<Due>) -> Result<Item> {
        self.update(workspace, Kind::Todo, id, |item| {
            item.set_due(due);
            item.set_snoozed_until(None);
            Ok(())
        })
    }

    pub fn set_priority(&self, workspace: &str, id: &str, priority: Priority) -> Result<Item> {
        self.update(workspace, Kind::Todo, id, |item| {
            item.set_priority(priority);
            Ok(())
        })
    }

    pub fn snooze(&self, workspace: &str, id: &str, until: DateTime) -> Result<Item> {
        self.update(workspace, Kind::Todo, id, |item| {
            item.set_snoozed_until(Some(until));
            Ok(())
        })
    }

    pub fn set_show_from(
        &self,
        workspace: &str,
        id: &str,
        show_from: Option<ShowFrom>,
    ) -> Result<Item> {
        self.update(workspace, Kind::Todo, id, |item| {
            item.set_show_from(show_from);
            Ok(())
        })
    }

    pub fn move_todo(
        &self,
        workspace: &str,
        id: &str,
        position: usize,
        context: &Context,
    ) -> Result<()> {
        let mut list: Vec<Item> = self
            .load_all(workspace, Kind::Todo)?
            .items
            .into_iter()
            .filter(|item| !item.done && !views::is_later(item, context))
            .collect();
        list.sort_by(|a, b| views::compare(Sort::Manual, a, b, context.reminder_time));
        let Some(from) = list.iter().position(|item| item.id == id) else {
            self.load(workspace, Kind::Todo, id)?;
            return Err(Error::InvalidArgument(format!(
                "todo {id:?} is done or not shown yet"
            )));
        };
        let moved = list.remove(from);
        list.insert(position.min(list.len()), moved);
        let mut previous: Option<String> = None;
        for index in 0..list.len() {
            let rank_of = |item: &Item| (item.id != id).then(|| item.order.clone()).flatten();
            let above = |rank: &String| previous.as_ref().is_none_or(|p| rank > p);
            if let Some(rank) = rank_of(&list[index]).filter(above) {
                previous = Some(rank);
                continue;
            }
            let next = list.get(index + 1).and_then(rank_of).filter(above);
            let rank = rank::between(previous.as_deref(), next.as_deref());
            list[index].set_order(rank.clone());
            self.save(workspace, &list[index])?;
            previous = Some(rank);
        }
        Ok(())
    }

    pub fn add_note(&self, workspace: &str, body: &str, folder: Option<&str>) -> Result<Item> {
        if let Some(folder) = folder {
            folders::check(folder)?;
            self.remember_folder(workspace, &mut self.folders(workspace)?, folder)?;
        }
        self.create(workspace, Kind::Note, |item| {
            item.set_note_body(body);
            item.set_folder(folder.map(str::to_string));
        })
    }

    pub fn edit_note(
        &self,
        workspace: &str,
        id: &str,
        body: &str,
        base: Option<&str>,
    ) -> Result<Item> {
        if let Some(base) = base
            && self.load(workspace, Kind::Note, id)?.body.trim_end() != base.trim_end()
        {
            self.keep_conflict_copy(workspace, Kind::Note, id)?;
        }
        self.update(workspace, Kind::Note, id, |item| {
            item.set_note_body(body);
            Ok(())
        })
    }

    fn keep_conflict_copy(&self, workspace: &str, kind: Kind, id: &str) -> Result<()> {
        let path = self.item_path(workspace, kind, id)?;
        let content = fs::read(&path).map_err(Error::io(&path))?;
        let stamp = self.env.now().datetime().strftime("%Y%m%d-%H%M%S");
        let mut attempt = 1;
        loop {
            let suffix = if attempt == 1 {
                String::new()
            } else {
                format!("-{attempt}")
            };
            let copy = path.with_file_name(format!(
                "{id}{CONFLICT_MARK}{stamp}-{STALE_EDIT_DEVICE}{suffix}.md"
            ));
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&copy)
            {
                Ok(mut file) => return file.write_all(&content).map_err(Error::io(&copy)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => attempt += 1,
                Err(error) => return Err(Error::io(&copy)(error)),
            }
        }
    }

    pub fn set_check(
        &self,
        workspace: &str,
        kind: Kind,
        id: &str,
        index: usize,
        checked: bool,
    ) -> Result<Item> {
        self.update(workspace, kind, id, |item| {
            match kind {
                Kind::Note => item.body = markdown::set_check(&item.body, index, checked)?,
                Kind::Todo => {
                    let details = markdown::set_check(item.details(), index, checked)?;
                    let text = item.text().to_string();
                    item.set_todo_body(&text, &details);
                }
            }
            Ok(())
        })
    }

    fn copies_of(&self, workspace: &str, kind: Kind, id: &str) -> Result<Vec<ConflictCopy>> {
        Ok(self
            .load_all(workspace, kind)?
            .conflicts
            .into_iter()
            .filter(|copy| copy.item_id == id)
            .collect())
    }

    pub fn delete(&self, workspace: &str, kind: Kind, id: &str) -> Result<()> {
        let path = self.item_path(workspace, kind, id)?;
        if !path.is_file() {
            return Err(Error::NotFound(format!("{} {id:?}", kind_name(kind))));
        }
        let dir = path
            .parent()
            .expect("item paths have a parent")
            .to_path_buf();
        for copy in self.copies_of(workspace, kind, id)? {
            let copy_path = dir.join(&copy.file);
            fs::remove_file(&copy_path).map_err(Error::io(&copy_path))?;
        }
        fs::remove_file(&path).map_err(Error::io(&path))
    }

    pub fn move_to_workspace(
        &self,
        workspace: &str,
        kind: Kind,
        id: &str,
        target: &str,
    ) -> Result<()> {
        let path = self.item_path(workspace, kind, id)?;
        if !path.is_file() {
            return Err(Error::NotFound(format!("{} {id:?}", kind_name(kind))));
        }
        let target_path = self.item_path(target, kind, id)?;
        if target_path.exists() {
            return Err(Error::AlreadyExists(format!(
                "{} {id:?} in {target:?}",
                kind_name(kind)
            )));
        }
        let from = path.parent().expect("item paths have a parent");
        let to = target_path.parent().expect("item paths have a parent");
        fs::create_dir_all(to).map_err(Error::io(to))?;
        for copy in self.copies_of(workspace, kind, id)? {
            let destination = to.join(&copy.file);
            fs::rename(from.join(&copy.file), &destination).map_err(Error::io(&destination))?;
        }
        fs::rename(&path, &target_path).map_err(Error::io(&target_path))
    }

    pub fn has_conflict(&self, workspace: &str, kind: Kind, id: &str) -> Result<bool> {
        let dir = self.workspace_dir(workspace)?.join(kind.dir());
        let prefix = format!("{id}{CONFLICT_MARK}");
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(Error::io(&dir)(error)),
        };
        Ok(entries
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .any(|name| name.starts_with(&prefix) && name.ends_with(".md")))
    }

    pub fn resolve_conflict(
        &self,
        workspace: &str,
        kind: Kind,
        id: &str,
        keep: &str,
    ) -> Result<()> {
        let path = self.item_path(workspace, kind, id)?;
        let copies = self.copies_of(workspace, kind, id)?;
        if copies.is_empty() {
            return Err(Error::NotFound(format!(
                "conflict for {} {id:?}",
                kind_name(kind)
            )));
        }
        let dir = path.parent().expect("item paths have a parent");
        if keep != "current" {
            let copy = copies
                .iter()
                .find(|copy| copy.file == keep)
                .ok_or_else(|| Error::NotFound(format!("conflict copy {keep:?}")))?;
            let mut item = copy.version.clone();
            item.touch(self.timestamp());
            self.save(workspace, &item)?;
        }
        for copy in copies {
            let copy_path = dir.join(&copy.file);
            fs::remove_file(&copy_path).map_err(Error::io(&copy_path))?;
        }
        Ok(())
    }
}

pub(crate) fn list_workspaces(root: &Path) -> Result<Vec<String>> {
    let mut names: Vec<String> = fs::read_dir(root)
        .map_err(Error::io(root))?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name().into_string().ok()?;
            (!name.starts_with(['.', '~']) && entry.path().is_dir()).then_some(name)
        })
        .collect();
    names.sort_by(|a, b| {
        a.to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| a.cmp(b))
    });
    Ok(names)
}

pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Todo => "todo",
        Kind::Note => "note",
    }
}

fn check_reference(what: &str, value: &str) -> Result<()> {
    let valid = !value.is_empty()
        && !value.starts_with(['.', '~'])
        && !value.contains(['/', '\\'])
        && !value.chars().any(char::is_control)
        && !value.contains(CONFLICT_MARK);
    if valid {
        Ok(())
    } else {
        Err(Error::InvalidArgument(format!("invalid {what} {value:?}")))
    }
}

fn check_todo_text(text: &str) -> Result<()> {
    let text = text.trim();
    if text.is_empty() || text.contains('\n') {
        return Err(Error::InvalidArgument(
            "todo text must be one non-empty line".to_string(),
        ));
    }
    Ok(())
}

fn conflict_name(file: &str) -> Option<(String, Option<DateTime>, String)> {
    let stem = file.strip_suffix(".md")?;
    let (item_id, rest) = stem.split_once(CONFLICT_MARK)?;
    let when = rest
        .get(..15)
        .and_then(|stamp| DateTime::strptime("%Y%m%d-%H%M%S", stamp).ok());
    let device = rest.get(16..23).unwrap_or_default().to_string();
    Some((item_id.to_string(), when, device))
}

fn read_item(path: &Path, kind: Kind, id: String) -> Result<Item> {
    let bytes = fs::read(path).map_err(Error::io(path))?;
    match String::from_utf8(bytes) {
        Ok(text) => Ok(Item::parse(kind, id, &text)),
        Err(error) => {
            let mut item = Item::parse(kind, id, &String::from_utf8_lossy(error.as_bytes()));
            item.issues.push("file is not valid UTF-8".to_string());
            Ok(item)
        }
    }
}

fn scanned_item(path: &Path, kind: Kind, id: String) -> Option<Item> {
    match read_item(path, kind, id.clone()) {
        Ok(item) => Some(item),
        Err(Error::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            let mut item = Item::parse(kind, id, "");
            item.issues.push(format!("file could not be read: {error}"));
            Some(item)
        }
    }
}

pub(crate) fn write_atomic(path: &Path, content: &str) -> Result<()> {
    let dir = path.parent().expect("item paths have a parent");
    fs::create_dir_all(dir).map_err(Error::io(dir))?;
    let temp = dir.join(format!(".memo-{}.tmp", ulid::Ulid::generate()));
    let written = fs::File::create(&temp)
        .and_then(|mut file| {
            file.write_all(content.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temp, path));
    if let Err(error) = written {
        let _ = fs::remove_file(&temp);
        return Err(Error::io(path)(error));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_writes_the_readme_only_when_it_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        Store::open(dir.path(), Box::new(crate::SystemEnvironment)).unwrap();
        let readme = dir.path().join("README.md");
        assert_eq!(fs::read_to_string(&readme).unwrap(), README);
        fs::write(&readme, "edited").unwrap();
        let store = Store::open(dir.path(), Box::new(crate::SystemEnvironment)).unwrap();
        assert_eq!(fs::read_to_string(&readme).unwrap(), "edited");
        assert!(store.workspaces().unwrap().is_empty());
    }

    #[test]
    fn an_edit_on_a_stale_base_keeps_the_current_version_as_a_conflict_copy() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path(), Box::new(crate::SystemEnvironment)).unwrap();
        store.create_workspace("w").unwrap();
        let id = store.add_note("w", "first\n", None).unwrap().id;
        let conflicts = |store: &Store| match store.handle(crate::Request::Conflicts {
            workspace: "w".into(),
        }) {
            Ok(crate::Response::Conflicts(list)) => list.conflicts,
            other => panic!("unexpected reply {other:?}"),
        };
        store
            .edit_note("w", &id, "from the phone\n", Some("first\n"))
            .unwrap();
        assert!(conflicts(&store).is_empty());
        store
            .edit_note("w", &id, "from the desktop\n", Some("first\n"))
            .unwrap();
        let found = conflicts(&store);
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].current.as_ref().unwrap().body,
            "from the desktop\n"
        );
        assert_eq!(found[0].copies.len(), 1);
        assert_eq!(found[0].copies[0].device, STALE_EDIT_DEVICE);
        assert_eq!(found[0].copies[0].version.body, "from the phone\n");
        store
            .edit_note("w", &id, "desktop again\n", Some("first\n"))
            .unwrap();
        store
            .edit_note("w", &id, "and again\n", Some("first\n"))
            .unwrap();
        assert_eq!(conflicts(&store)[0].copies.len(), 3);
    }

    #[test]
    fn parses_conflict_copy_names() {
        let (item_id, when, device) =
            conflict_name("01ABC.sync-conflict-20261207-101500-ABCDEF7.md").unwrap();
        assert_eq!(item_id, "01ABC");
        assert_eq!(device, "ABCDEF7");
        assert_eq!(when.unwrap().to_string(), "2026-12-07T10:15:00");
        let (nested, ..) = conflict_name(
            "X.sync-conflict-20261207-101500-ABCDEF7.sync-conflict-20261208-101500-BBBBBB2.md",
        )
        .unwrap();
        assert_eq!(nested, "X");
        assert!(conflict_name("plain.md").is_none());
    }

    #[test]
    fn scans_skip_vanished_files_and_report_unreadable_ones() {
        let dir = tempfile::tempdir().unwrap();
        assert!(scanned_item(&dir.path().join("gone.md"), Kind::Todo, "gone".into()).is_none());
        let unreadable = dir.path().join("dir.md");
        fs::create_dir(&unreadable).unwrap();
        let item = scanned_item(&unreadable, Kind::Todo, "dir".into()).unwrap();
        assert_eq!(item.text(), "");
        assert!(item.issues[0].starts_with("file could not be read: "));
    }
}
