use super::ContextData;
use crate::config::save;
use anyhow::{Result, ensure};
use std::{fs, path::Path};

const IMPORT: &str = "@~/.claude/CLAUDE.md";
const NEW_FILE: &str =
    "<!-- guise: shared instructions file -->\n@~/.claude/CLAUDE.md\n<!-- /guise -->\n\n";
const BLOCK: &str =
    "<!-- guise: shared instructions -->\n@~/.claude/CLAUDE.md\n<!-- /guise -->\n\n";

pub(super) fn check_import(ctx: &ContextData) -> Result<()> {
    let shared = ctx.home.join(".claude/CLAUDE.md");
    let local = ctx.dir.join("CLAUDE.md");
    ensure!(
        shared.is_file(),
        "missing shared instructions: {}",
        shared.display()
    );
    let linked = local.is_symlink() && local.canonicalize()? == shared.canonicalize()?;
    ensure!(
        linked
            || (!local.is_symlink()
                && local.is_file()
                && fs::read_to_string(local)?
                    .lines()
                    .any(|s| s.trim() == IMPORT)),
        "missing instruction import · check CLAUDE.md and run guise init"
    );
    Ok(())
}

pub(super) fn sync(ctx: &ContextData, changes: &mut Vec<String>) -> Result<()> {
    let enabled = ctx.flag("share_instructions");
    if sync_instructions(
        &ctx.dir.join("CLAUDE.md"),
        &ctx.home.join(".claude/CLAUDE.md"),
        enabled,
    )? {
        let action = if enabled { "Shared" } else { "Unshared" };
        changes.push(format!("{action} CLAUDE.md → {}", ctx.profile));
    }
    Ok(())
}

fn sync_instructions(local: &Path, shared: &Path, enabled: bool) -> Result<bool> {
    if enabled {
        ensure!(
            shared.is_file(),
            "missing shared instructions: {}",
            shared.display()
        );
    }
    if local.is_symlink() {
        ensure!(
            !enabled || local.canonicalize()? == shared.canonicalize()?,
            "refusing to edit linked {}",
            local.display()
        );
        return Ok(false);
    }
    if !local.try_exists()? {
        if enabled {
            save(local, NEW_FILE)?;
        }
        return Ok(enabled);
    }
    ensure!(
        local.is_file(),
        "expected a regular file: {}",
        local.display()
    );
    let text = fs::read_to_string(local)?;
    if enabled {
        if text.lines().any(|line| line.trim() == IMPORT) {
            return Ok(false);
        }
        save(local, &format!("{BLOCK}{text}"))?;
    } else if text == NEW_FILE {
        fs::remove_file(local)?;
    } else if let Some(rest) = text
        .strip_prefix(BLOCK)
        .or_else(|| text.strip_prefix(NEW_FILE))
    {
        save(local, rest)?;
    } else {
        return Ok(false);
    }
    Ok(true)
}
