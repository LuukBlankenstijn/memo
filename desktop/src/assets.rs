use std::borrow::Cow;

use gpui_kit::assets::{Assets, icon_assets};
use gpui_kit::{AssetSource, Result, SharedString};

icon_assets!(
    MemoIcons,
    [
        FolderPlus,
        GitMerge,
        ListTodo,
        Notebook,
        Square,
        SquareCheck,
        SquarePen,
        TextAlignStart,
        Trash,
        GripVertical,
        FolderInput,
        AlarmClock,
        Undo2,
        X,
        ChevronDown,
        ChevronUp,
        Bell,
        BellOff,
        Clock
    ]
);

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = MemoIcons.load(path)? {
            return Ok(Some(bytes));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = Assets.list(path)?;
        paths.extend(MemoIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}
