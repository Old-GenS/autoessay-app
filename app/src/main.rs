//! The desktop app: a window over the same code the command line uses.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail, ensure};
use autoessay::key::{find_key, keys_file, save_key};
use autoessay::openrouter::{Model, OpenRouter};
use autoessay::papers::Library;
use autoessay::request::{Reader, Request, Style};
use autoessay::write::{Progress, essay_folder, write_essay};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

/// One essay at a time, so a double click can't spend twice.
static WRITING: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Serialize)]
#[serde(rename_all = "lowercase", tag = "kind", content = "text")]
enum Update {
    Stage(&'static str),
    /// Dollars so far.
    Spent(f64),
    Step(String),
    Work(String),
    Draft(String),
}

#[derive(Serialize)]
struct Listed {
    id: String,
    title: String,
}

#[derive(Serialize)]
struct Opened {
    essay: String,
    review: String,
    /// Empty if the essay is from before there were reviewers.
    revisions: String,
    draft: String,
    research: String,
    outline: String,
}

/// Runs slow work off the window's thread, and turns an error into text the window can show.
async fn background<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T, String> {
    let done = tauri::async_runtime::spawn_blocking(work).await;
    done.map_err(|error| error.to_string())?.map_err(|error| format!("{error:#}"))
}

fn essays(app: &AppHandle) -> Result<PathBuf> {
    Ok(app.path().app_data_dir()?.join("essays"))
}

/// The essay's folder. The id has to be a plain folder name, so it can't point anywhere else.
fn folder(essays: &Path, id: &str) -> Result<PathBuf> {
    let mut parts = Path::new(id).components();
    let plain = matches!((parts.next(), parts.next()), (Some(Component::Normal(_)), None));
    ensure!(plain, "That is not an essay.");
    Ok(essays.join(id))
}

#[tauri::command]
async fn has_key() -> Result<bool, String> {
    background(|| Ok(find_key()?.is_some())).await
}

/// Test the key with OpenRouter, and save it only if it works.
#[tauri::command]
async fn add_key(key: String) -> Result<(), String> {
    background(move || {
        let key = key.trim();
        ensure!(!key.is_empty(), "Paste your key first.");
        OpenRouter::new(key)?.key_info()?;
        save_key(&keys_file()?, key)
    })
    .await
}

#[tauri::command]
async fn list_essays(app: AppHandle) -> Result<Vec<Listed>, String> {
    background(move || list(&essays(&app)?)).await
}

/// Finished essays, newest first.
fn list(essays: &Path) -> Result<Vec<Listed>> {
    let mut found = Vec::new();
    if !essays.is_dir() {
        return Ok(found);
    }
    for entry in fs::read_dir(essays)? {
        let entry = entry?;
        if let Ok(essay) = fs::read_to_string(entry.path().join("essay.md")) {
            let title = essay.lines().next().unwrap_or_default().trim_start_matches("# ").to_string();
            found.push(Listed { id: entry.file_name().to_string_lossy().into_owned(), title });
        }
    }
    // Folder names start with the date and time.
    found.sort_by(|a, b| b.id.cmp(&a.id));
    Ok(found)
}

#[tauri::command]
async fn open_essay(app: AppHandle, id: String) -> Result<Opened, String> {
    background(move || {
        let folder = folder(&essays(&app)?, &id)?;
        let read = |name| fs::read_to_string(folder.join(name)).with_context(|| format!("Could not open {name}"));
        let revisions = if folder.join("revisions.md").exists() { read("revisions.md")? } else { String::new() };
        Ok(Opened { essay: read("essay.md")?, review: read("review.md")?, revisions, draft: read("draft.md")?, research: read("research.md")?, outline: read("outline.md")? })
    })
    .await
}

/// OpenRouter's current models, for the pickers. Needs no key.
#[tauri::command]
async fn list_models() -> Result<Vec<Model>, String> {
    background(|| OpenRouter::new("")?.models()).await
}

#[allow(clippy::too_many_arguments)] // One for each field on the New essay screen.
/// Write an essay, sending progress as it goes. Returns the new essay's id.
#[tauri::command]
async fn write(
    app: AppHandle,
    topic: String,
    words: usize,
    style: Style,
    reader: Reader,
    notes: String,
    writer: Option<String>,
    reviewer: Option<String>,
    updates: Channel<Update>,
) -> Result<String, String> {
    if WRITING.swap(true, Ordering::SeqCst) {
        return Err("An essay is already being written.".into());
    }
    let done = background(move || {
        let topic = topic.trim().to_string();
        ensure!(!topic.is_empty(), "Type a topic first.");
        ensure!((100..=10_000).contains(&words), "The length has to be between 100 and 10,000 words.");
        let (key, _) = find_key()?.context("Add your OpenRouter key first.")?;
        let client = OpenRouter::new(&key)?.choose(writer, reviewer)?;
        let folder = essay_folder(&essays(&app)?, &topic);
        let show = |progress: Progress| {
            let update = match progress {
                Progress::Stage(name) => Update::Stage(name),
                Progress::Step(text) => Update::Step(text.into()),
                Progress::Work(text) => Update::Work(text.into()),
                Progress::Draft(text) => Update::Draft(text.into()),
            };
            // If the window is gone there is no one to tell. The essay is still saved.
            let _ = updates.send(update);
            let _ = updates.send(Update::Spent(client.spent()));
        };
        write_essay(&client, &Library::new()?, &Request { topic, words, style, reader, notes }, &folder, &show)?;
        Ok(folder.file_name().context("The essay has no folder")?.to_string_lossy().into_owned())
    })
    .await;
    WRITING.store(false, Ordering::SeqCst);
    done
}

/// Ask where to save a copy. Returns false if the person cancels.
#[tauri::command]
async fn save_copy(app: AppHandle, id: String) -> Result<bool, String> {
    background(move || {
        let essay = folder(&essays(&app)?, &id)?.join("essay.md");
        let name = format!("{}.md", id.get(18..).unwrap_or("essay"));
        let picked = app.dialog().file().set_file_name(name).add_filter("Markdown", &["md"]).blocking_save_file();
        let Some(place) = picked else { return Ok(false) };
        fs::copy(essay, place.into_path()?).context("Could not save the copy")?;
        Ok(true)
    })
    .await
}

#[tauri::command]
async fn open_link(app: AppHandle, url: String) -> Result<(), String> {
    background(move || {
        if !url.starts_with("https://") && !url.starts_with("http://") {
            bail!("That is not a web link.");
        }
        Ok(app.opener().open_url(url, None::<&str>)?)
    })
    .await
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            has_key, add_key, list_essays, open_essay, list_models, write, save_copy, open_link
        ])
        .run(tauri::generate_context!())
        .expect("the app could not start");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_essay_id_cannot_leave_the_essays_folder() {
        let essays = Path::new("/essays");
        assert_eq!(folder(essays, "2026-trees").unwrap(), Path::new("/essays/2026-trees"));
        for bad in ["", ".", "..", "../secrets", "a/b", "/etc"] {
            assert!(folder(essays, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_finished_essays_are_listed_newest_first() {
        let essays = std::env::temp_dir().join(format!("autoessay-list-{}", std::process::id()));
        for (id, file) in [("2026-01-a", "essay.md"), ("2026-02-b", "essay.md"), ("2026-03-c", "draft.md")] {
            fs::create_dir_all(essays.join(id)).unwrap();
            fs::write(essays.join(id).join(file), format!("# Title {id}\n\nText")).unwrap();
        }
        let titles: Vec<String> = list(&essays).unwrap().into_iter().map(|e| e.title).collect();
        assert_eq!(titles, ["Title 2026-02-b", "Title 2026-01-a"]);
        fs::remove_dir_all(essays).unwrap();
    }
}
