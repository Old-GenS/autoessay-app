//! The OpenRouter key, stored the way agent-hive does it.
//!
//! One private file, `~/.config/autoessay/env`, holds `OPENROUTER_API_KEY=...`. The command line
//! and the app window both use it. Lookup order: the environment, the saved file, then a `.env`
//! file in the current folder.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

pub const ENV_NAME: &str = "OPENROUTER_API_KEY";

pub fn keys_file() -> Result<PathBuf> {
    let config = match std::env::var_os("XDG_CONFIG_HOME").filter(|dir| !dir.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => std::env::home_dir().context("Could not find your home folder")?.join(".config"),
    };
    Ok(config.join("autoessay/env"))
}

/// The key and where it came from, or `None` when there is no key.
pub fn find_key() -> Result<Option<(String, String)>> {
    let from_env = std::env::var(ENV_NAME).unwrap_or_default();
    if !from_env.trim().is_empty() {
        let source = format!("the {ENV_NAME} environment variable");
        return Ok(Some((from_env.trim().to_string(), source)));
    }
    for file in [keys_file()?, PathBuf::from(".env")] {
        if let Some(key) = read_key(&file)? {
            return Ok(Some((key, file.display().to_string())));
        }
    }
    Ok(None)
}

pub fn read_key(file: &Path) -> Result<Option<String>> {
    if !file.is_file() {
        return Ok(None);
    }
    let text = fs::read_to_string(file).with_context(|| format!("Could not read {}", file.display()))?;
    let quotes = ['"', '\'', '“', '”', '‘', '’'];
    Ok(text
        .lines()
        .find_map(key_value)
        .map(|value| value.trim().trim_matches(quotes).to_string())
        .filter(|value| !value.is_empty()))
}

/// Save the key, keeping any other lines. Only this user can read the file.
pub fn save_key(file: &Path, key: &str) -> Result<()> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    ensure!(
        !key.is_empty() && key.len() <= 400 && key.chars().all(allowed),
        "That doesn't look like a key: it has spaces or odd characters in it."
    );
    let folder = file.parent().context("The key file has no folder")?;
    fs::create_dir_all(folder)?;
    let old = if file.exists() { fs::read_to_string(file)? } else { String::new() };
    let mut lines: Vec<&str> = old.lines().filter(|line| key_value(line).is_none()).collect();
    let new = format!("{ENV_NAME}={key}");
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

/// The value, if this line sets the key.
fn key_value(line: &str) -> Option<&str> {
    let line = line.trim_start_matches('\u{feff}').trim_start();
    let line = line.strip_prefix("export ").unwrap_or(line);
    let (name, value) = line.split_once('=')?;
    (name.trim() == ENV_NAME).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_privately_and_keeps_other_lines() {
        let folder = std::env::temp_dir().join(format!("autoessay-key-{}", std::process::id()));
        let file = folder.join("env");
        assert_eq!(read_key(&file).unwrap(), None);

        save_key(&file, "first").unwrap();
        fs::write(&file, "# note\nexport OPENROUTER_API_KEY = \"first\"\r\n").unwrap();
        assert_eq!(read_key(&file).unwrap().as_deref(), Some("first"));

        save_key(&file, "second").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "# note\nOPENROUTER_API_KEY=second\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert!(save_key(&file, "two words").is_err());
        fs::remove_dir_all(folder).unwrap();
    }
}
