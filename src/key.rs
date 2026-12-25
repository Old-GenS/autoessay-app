//! The keys, stored the way agent-hive does it.
//!
//! One private file, `~/.config/autoessay/env`, holds `OPENROUTER_API_KEY=...` and, if there is one,
//! `OPENALEX_API_KEY=...`. The command line and the app window both use it. Lookup order: the environment, the saved file, then a `.env`
//! file in the current folder.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use clap::ValueEnum;
use serde::Deserialize;

use crate::openrouter::OpenRouter;
use crate::papers::Library;

/// What a key is for.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
#[value(rename_all = "lowercase")]
pub enum Service {
    /// The AI models. Nothing works without it.
    OpenRouter,
    /// Research papers. Optional and free, and searches with one are never turned away when OpenAlex is busy.
    OpenAlex,
}

impl Service {
    fn env_name(self) -> &'static str {
        match self {
            Service::OpenRouter => "OPENROUTER_API_KEY",
            Service::OpenAlex => "OPENALEX_API_KEY",
        }
    }
}

/// Test a key with its service, and save it only if it works.
pub fn add_key(service: Service, key: &str) -> Result<PathBuf> {
    let key = key.trim();
    ensure!(!key.is_empty(), "Paste your key first.");
    match service {
        Service::OpenRouter => OpenRouter::new(key)?.key_info().map(drop)?,
        Service::OpenAlex => Library::new(Some(key.to_string()))?.test()?,
    }
    let file = keys_file()?;
    save_key(&file, service, key)?;
    Ok(file)
}

pub fn keys_file() -> Result<PathBuf> {
    let config = match std::env::var_os("XDG_CONFIG_HOME").filter(|dir| !dir.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => std::env::home_dir().context("Could not find your home folder")?.join(".config"),
    };
    Ok(config.join("autoessay/env"))
}

/// The key and where it came from, or `None` when there is no key.
pub fn find_key(service: Service) -> Result<Option<(String, String)>> {
    let name = service.env_name();
    let from_env = std::env::var(name).unwrap_or_default();
    if !from_env.trim().is_empty() {
        let source = format!("the {name} environment variable");
        return Ok(Some((from_env.trim().to_string(), source)));
    }
    for file in [keys_file()?, PathBuf::from(".env")] {
        if let Some(key) = read_key(&file, service)? {
            return Ok(Some((key, file.display().to_string())));
        }
    }
    Ok(None)
}

fn read_key(file: &Path, service: Service) -> Result<Option<String>> {
    if !file.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(file).with_context(|| format!("Could not read {}", file.display()))?;
    let quotes = ['"', '\'', '“', '”', '‘', '’'];
    Ok(text
        .lines()
        .find_map(|line| key_value(line, service))
        .map(|value| value.trim().trim_matches(quotes).to_string())
        .filter(|value| !value.is_empty()))
}

/// Save the key, keeping any other lines. Only this user can read the file.
fn save_key(file: &Path, service: Service, key: &str) -> Result<()> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    ensure!(
        !key.is_empty() && key.len() <= 400 && key.chars().all(allowed),
        "That doesn't look like a key: it has spaces or odd characters in it."
    );
    let folder = file.parent().context("The key file has no folder")?;
    fs::create_dir_all(folder)?;
    let old = if file.exists() { fs::read_to_string(file)? } else { String::new() };
    let mut lines: Vec<&str> = old.lines().filter(|line| key_value(line, service).is_none()).collect();
    let new = format!("{}={key}", service.env_name());
    lines.push(&new);

    // Written to a private temporary file first, so a crash can't leave half a file.
    let temp = folder.join(format!(".env.tmp-{}", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&temp)?.write_all((lines.join("\n") + "\n").as_bytes())?;
    fs::rename(&temp, file).with_context(|| format!("Could not save {}", file.display()))
}

/// The value, if this line sets this service's key.
fn key_value(line: &str, service: Service) -> Option<&str> {
    let line = line.trim_start_matches('\u{feff}').trim_start();
    let line = line.strip_prefix("export ").unwrap_or(line);
    let (name, value) = line.split_once('=')?;
    (name.trim() == service.env_name()).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_privately_and_keeps_other_lines() {
        let folder = std::env::temp_dir().join(format!("autoessay-key-{}", std::process::id()));
        let file = folder.join("env");
        assert_eq!(read_key(&file, Service::OpenRouter).unwrap(), None);

        save_key(&file, Service::OpenRouter, "first").unwrap();
        fs::write(&file, "# note\nexport OPENROUTER_API_KEY = \"first\"\r\n").unwrap();
        assert_eq!(read_key(&file, Service::OpenRouter).unwrap().as_deref(), Some("first"));

        save_key(&file, Service::OpenRouter, "second").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "# note\nOPENROUTER_API_KEY=second\n");
        save_key(&file, Service::OpenAlex, "papers").unwrap();
        assert_eq!(read_key(&file, Service::OpenRouter).unwrap().as_deref(), Some("second"));
        assert_eq!(read_key(&file, Service::OpenAlex).unwrap().as_deref(), Some("papers"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert!(save_key(&file, Service::OpenRouter, "two words").is_err());
        fs::remove_dir_all(folder).unwrap();
    }
}
