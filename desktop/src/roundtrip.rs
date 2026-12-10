use gpui_kit::base::text::MarkdownExtensions;
use markdown_editor::BlockEditorModel;
use memo_core::{Request, Response, Store};

pub fn canonical(body: &str) -> Option<String> {
    BlockEditorModel::from_markdown(body, MarkdownExtensions::default())
        .ok()
        .map(|model| model.source())
}

pub fn unchanged(body: &str, canonical: &str) -> bool {
    body.trim_end() == canonical.trim_end()
}

pub fn report(store: &Store) -> i32 {
    let Ok(Response::Workspaces(list)) = store.handle(Request::Workspaces) else {
        eprintln!("cannot list workspaces");
        return 2;
    };
    let (mut total, mut changed) = (0, 0);
    for workspace in list.workspaces {
        let Ok(Response::Notes(notes)) = store.handle(Request::Notes {
            workspace: workspace.name.clone(),
        }) else {
            continue;
        };
        for row in notes.notes {
            let Ok(Response::Note(note)) = store.handle(Request::Note {
                workspace: workspace.name.clone(),
                id: row.id.clone(),
            }) else {
                continue;
            };
            total += 1;
            match canonical(&note.body) {
                Some(output) if unchanged(&note.body, &output) => {}
                Some(output) => {
                    changed += 1;
                    println!("--- {}/{} ({})", workspace.name, row.id, row.title);
                    for (before, after) in note
                        .body
                        .lines()
                        .zip(output.lines())
                        .filter(|(before, after)| before != after)
                    {
                        println!("- {before}\n+ {after}");
                    }
                    let (before, after) = (note.body.lines().count(), output.lines().count());
                    if before != after {
                        println!("  lines: {before} -> {after}");
                    }
                }
                None => {
                    changed += 1;
                    println!(
                        "--- {}/{} ({}): the editor cannot parse it",
                        workspace.name, row.id, row.title
                    );
                }
            }
        }
    }
    println!("{changed} of {total} notes would change when saved unedited");
    i32::from(changed > 0)
}
