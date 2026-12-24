use crate::check::check_options;
use anyhow::{bail, Context, Result};
use archmonitor_core::find_project_root;
use clap::Args;
use serde_json::{json, Value};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

const INSTRUCTIONS: &str = include_str!("../../templates/agent-instructions.md");
const START: &str = "<!-- archmonitor:start -->";
const END: &str = "<!-- archmonitor:end -->";
const SETTINGS: &str = ".claude/settings.json";

#[derive(Args, Debug)]
pub struct SetupArgs {
    /// Commit that the agent compares its change with
    #[arg(long, value_name = "COMMIT", default_value = "origin/main")]
    base: String,
    /// Also let Claude Code run the check before it finishes
    #[arg(long)]
    claude_hook: bool,
}

impl SetupArgs {
    pub fn run(self) -> Result<u8> {
        if !is_plain(&self.base) {
            bail!(
                "'{}' is not the name of a branch, tag, or commit",
                self.base
            );
        }
        let root = check_options(None)?.project_root;
        let config = find_project_root(&root)?.1;
        let config = config.file_name().unwrap_or_default().to_string_lossy();
        let section = INSTRUCTIONS
            .replace("{config}", &config)
            .replace("{base}", &self.base);

        let path = root.join("AGENTS.md");
        let old = read(&path)?.unwrap_or_default();
        let new = with_section(&old, &section)
            .with_context(|| format!("{} has only one of the two markers", path.display()))?;
        write(&path, &new)?;
        let claude = read(&root.join("CLAUDE.md"))?;
        if claude.is_some_and(|text| !text.contains("@AGENTS.md")) {
            println!("Claude Code reads CLAUDE.md here and not AGENTS.md. Add the line `@AGENTS.md` to CLAUDE.md.");
        }
        if self.claude_hook {
            add_hook(&root, &self.base)?;
        }
        Ok(0)
    }
}

/// Write the settings of Claude Code. A file that exists belongs to the project, so
/// a person adds the hook there.
fn add_hook(root: &Path, base: &str) -> Result<()> {
    let command = format!("archmonitor agent-hook --base {base}");
    let hook = json!([{ "hooks": [{ "type": "command", "command": command }] }]);
    let settings = json!({ "hooks": { "Stop": hook } });
    let settings = format!("{settings:#}\n");
    let path = root.join(SETTINGS);
    match read(&path)? {
        None => {
            fs::create_dir_all(root.join(".claude")).context("failed to create .claude")?;
            write(&path, &settings)
        }
        Some(text) if has_hook(&text, &command) => Ok(()),
        Some(_) => {
            println!(
                "{} exists. Add this hook to it:\n{settings}",
                path.display()
            );
            Ok(())
        }
    }
}

/// Whether the settings run `command` when Claude Code wants to finish.
fn has_hook(settings: &str, command: &str) -> bool {
    let settings: Value = serde_json::from_str(settings).unwrap_or_default();
    let groups = settings["hooks"]["Stop"].as_array().into_iter().flatten();
    let mut hooks = groups.flat_map(|group| group["hooks"].as_array().into_iter().flatten());
    hooks.any(|hook| hook["command"] == command)
}

/// Whether a shell takes the name as one word.
fn is_plain(name: &str) -> bool {
    let is_plain = |ch: char| ch.is_ascii_alphanumeric() || "/._-~^@".contains(ch);
    !name.is_empty() && !name.starts_with('-') && name.chars().all(is_plain)
}

/// Replace the section between the markers, or add it at the end.
fn with_section(text: &str, section: &str) -> Option<String> {
    let section = format!("{START}\n{section}{END}");
    match (text.find(START), text.find(END)) {
        (Some(start), Some(end)) if start < end => {
            let after = &text[end + END.len()..];
            Some(format!("{}{section}{after}", &text[..start]))
        }
        (None, None) if text.trim().is_empty() => Some(format!("{section}\n")),
        (None, None) => Some(format!("{}\n\n{section}\n", text.trim_end())),
        _ => None,
    }
}

fn read(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("failed to read {}", path.display())),
    }
}

fn write(path: &Path, text: &str) -> Result<()> {
    fs::write(path, text).with_context(|| format!("failed to write {}", path.display()))?;
    println!("Wrote {}", path.display());
    Ok(())
}
