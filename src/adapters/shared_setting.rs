use super::{ContextData, Resource, check_protected};
use crate::config::save;
use anyhow::{Context, Result, ensure};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

fn settings(path: &Path) -> Result<Map<String, Value>> {
    ensure!(path.is_file(), "missing settings file: {}", path.display());
    serde_json::from_slice(&fs::read(path)?)
        .map_err(|_| anyhow::anyhow!("expected a JSON object in {}", path.display()))
}

// Record ownership without persisting the executable command a second time.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Marker {
    key: String,
    digest: String,
    created_file: bool,
}

fn digest(value: &Value) -> String {
    format!("{:x}", Sha256::digest(value.to_string()))
}

pub(super) fn reconcile(
    ctx: &ContextData,
    spec: &Resource,
    key: &str,
    validate: fn(&Value) -> bool,
    changes: Option<&mut Vec<String>>,
) -> Result<()> {
    let enabled = ctx.flag(&format!("share_{}", spec.name));
    let marker = ctx.dir.join(format!(".guise-shared-{}", spec.name));
    check_protected(&marker)?;
    if !enabled && !marker.try_exists()? {
        return Ok(());
    }
    let local = ctx.dir.join(spec.file);
    ensure!(
        !enabled || !ctx.flag("share_settings"),
        "settings already includes {key}; choose either settings or {}",
        spec.name
    );
    ensure!(
        !local.is_symlink(),
        "{} is linked; cannot manage {key} separately",
        local.display()
    );
    check_protected(&local)?;
    let exists = local.try_exists()?;
    let mut fields = if exists {
        settings(&local)?
    } else {
        Map::new()
    };
    let current = fields.get(key);
    let mut created_file = !exists;
    let mut owned = false;
    if marker.try_exists()? {
        ensure!(
            marker.is_file(),
            "invalid sharing marker: {}",
            marker.display()
        );
        let saved: Marker = serde_json::from_slice(&fs::read(&marker)?)
            .map_err(|_| anyhow::anyhow!("invalid sharing marker: {}", marker.display()))?;
        ensure!(
            saved.key == key
                && saved.digest.len() == 64
                && saved.digest.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid sharing marker: {}",
            marker.display()
        );
        owned = current.is_some_and(|v| digest(v) == saved.digest);
        created_file |= owned && saved.created_file;
    }
    if !enabled {
        if let Some(changes) = changes {
            if owned {
                fields.remove(key);
                if created_file && fields.is_empty() {
                    fs::remove_file(&local)?;
                } else {
                    write_settings(&local, &fields)?;
                }
            }
            fs::remove_file(marker)?;
            changes.push(format!("Unshared {key} → {}", ctx.profile));
        }
        return Ok(());
    }

    let source = ctx.home.join(spec.root).join(spec.file);
    let shared = settings(&source)?
        .remove(key)
        .with_context(|| format!("missing {key} in {}", source.display()))?;
    ensure!(validate(&shared), "invalid {key} in {}", source.display());
    ensure!(
        current.is_none() || owned,
        "local {key} in {} is not managed or was edited; move it before sharing",
        local.display()
    );
    if current == Some(&shared) {
        return Ok(());
    }
    let changes = changes.context("shared setting is missing or outdated · run guise init")?;
    let signature = serde_json::to_string(&Marker {
        key: key.into(),
        digest: digest(&shared),
        created_file,
    })?;
    fields.insert(key.into(), shared);
    write_settings(&local, &fields)?;
    save(&marker, &signature)?;
    changes.push(format!("Shared {key} → {}", ctx.profile));
    Ok(())
}

fn write_settings(path: &Path, fields: &Map<String, Value>) -> Result<()> {
    let mut json = serde_json::to_string_pretty(fields)?;
    json.push('\n');
    save(path, &json)
}
