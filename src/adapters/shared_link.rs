use super::ContextData;
use crate::config::{private_dir, save};
use anyhow::{Result, ensure};
use std::{
    fs::{self, File},
    io::{self, IsTerminal},
    os::unix::fs::{OpenOptionsExt, symlink},
    path::PathBuf,
};

// Guard common inline secrets without logging settings or parse errors.
fn credential_fields(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Object(fields) => fields.iter().any(|(key, value)| {
            let name = key.to_ascii_lowercase().replace(['-', '_'], "");
            [
                "apikey",
                "accesstoken",
                "refreshtoken",
                "authtoken",
                "bearertoken",
                "password",
                "secret",
                "privatekey",
                "authorization",
                "oauthtoken",
            ]
            .iter()
            .any(|suffix| name.ends_with(suffix))
                || matches!(
                    name.as_str(),
                    "token" | "credentials" | "tokens" | "httpheaders" | "headers" | "env"
                )
                || credential_fields(value)
        }),
        serde_json::Value::Array(entries) => entries.iter().any(credential_fields),
        _ => false,
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Resource {
    pub name: &'static str,
    pub root: &'static str,
    pub file: &'static str,
    pub kind: Kind,
}
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Directory,
    File,
    Import,
    Setting {
        key: &'static str,
        validate: fn(&serde_json::Value) -> bool,
    },
}
impl Kind {
    pub(super) fn is_link(self) -> bool {
        matches!(self, Self::Directory | Self::File)
    }
}
impl Resource {
    pub const fn new(
        name: &'static str,
        root: &'static str,
        file: &'static str,
        kind: Kind,
    ) -> Self {
        Self {
            name,
            root,
            file,
            kind,
        }
    }
}

pub(super) struct SharedLink {
    directory: bool,
    local: PathBuf,
    target: PathBuf,
    marker: PathBuf,
    resource: &'static str,
    enabled: bool,
}

impl SharedLink {
    pub(super) fn new(ctx: &ContextData, spec: &Resource) -> Self {
        Self {
            local: ctx.dir.join(spec.file),
            target: ctx.home.join(spec.root).join(spec.file),
            marker: ctx.dir.join(format!(".guise-shared-{}", spec.name)),
            resource: spec.name,
            enabled: ctx.flag(&format!("share_{}", spec.name)),
            directory: matches!(spec.kind, Kind::Directory),
        }
    }

    pub(super) fn prepare(&self, ctx: &ContextData) -> Result<()> {
        if self.target.try_exists()? || self.target.is_symlink() {
            return Ok(());
        }
        ensure!(
            !self.local.try_exists()?
                && (!self.local.is_symlink() || self.local.read_link()? == self.target),
            "{} already exists; move it before sharing {}",
            self.local.display(),
            self.resource
        );
        let path = self.target.strip_prefix(ctx.home)?.display();
        ensure!(
            io::stdin().is_terminal() && io::stderr().is_terminal(),
            "missing ~/{path}; run interactively or create it first"
        );
        ensure!(
            dialoguer::Confirm::new()
                .with_prompt(format!("Create ~/{path}?"))
                .default(true)
                .interact()?,
            "cancelled"
        );
        if self.directory {
            private_dir(&self.target)?;
        } else {
            private_dir(self.target.parent().unwrap())?;
            let mut file = File::options()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&self.target)?;
            if self.target.extension().is_some_and(|ext| ext == "json") {
                std::io::Write::write_all(&mut file, b"{}\n")?;
            }
        }
        Ok(())
    }

    // Check every requested link before changing any profile files.
    pub(super) fn validate(&self) -> Result<()> {
        if !self.enabled {
            return Ok(());
        }
        let valid = if self.directory {
            self.target.is_dir()
        } else {
            self.target.is_file()
        };
        ensure!(
            valid,
            "missing or invalid shared {}: {}",
            self.resource,
            self.target.display()
        );
        let resolved = self.target.canonicalize()?;
        ensure!(
            !matches!(
                resolved.file_name().and_then(|s| s.to_str()),
                Some(
                    "auth.json"
                        | ".credentials.json"
                        | "oauth_creds.json"
                        | "credentials"
                        | "hosts.yml"
                        | ".env"
                )
            ),
            "refusing to share a credential file"
        );
        if matches!(self.resource, "config" | "settings") {
            let raw = fs::read_to_string(&self.target)?;
            let data: serde_json::Value = if self.resource == "config" {
                toml::from_str(&raw).ok()
            } else {
                serde_json::from_str(&raw).ok()
            }
            .ok_or_else(|| anyhow::anyhow!("cannot validate shared {}", self.resource))?;
            ensure!(
                !credential_fields(&data),
                "refusing to share {} containing credential or environment fields",
                self.resource
            );
        }
        if self.local.is_symlink() {
            ensure!(
                self.local.canonicalize()? == self.target.canonicalize()?,
                "refusing to replace linked {}",
                self.local.display()
            );
        } else {
            ensure!(
                !self.local.try_exists()?,
                "{} already exists; move it or disable share_{}",
                self.local.display(),
                self.resource
            );
            ensure!(
                self.managed()? || (!self.marker.is_symlink() && !self.marker.try_exists()?),
                "unexpected sharing marker: {}",
                self.marker.display()
            );
        }
        Ok(())
    }

    fn stamp(&self) -> String {
        format!("guise: shared {}\n", self.resource)
    }
    fn managed(&self) -> Result<bool> {
        Ok(!self.marker.is_symlink()
            && self.marker.is_file()
            && fs::read_to_string(&self.marker)? == self.stamp())
    }

    pub(super) fn sync(&self, profile: &str, changes: &mut Vec<String>) -> Result<()> {
        let label = self.local.file_name().unwrap().to_string_lossy();
        if self.enabled {
            if self.local.is_symlink() {
                return Ok(());
            }
            symlink(&self.target, &self.local)?;
            if let Err(err) = save(&self.marker, &self.stamp()) {
                fs::remove_file(&self.local)?;
                return Err(err);
            }
            changes.push(format!("Shared {label} → {profile}"));
        } else if self.managed()? {
            if self.local.is_symlink() && self.local.read_link()? == self.target {
                fs::remove_file(&self.local)?;
                changes.push(format!("Unshared {label} → {profile}"));
            } else {
                changes.push(format!("Removed stale {label} marker → {profile}"));
            }
            fs::remove_file(&self.marker)?;
        }
        Ok(())
    }
}
