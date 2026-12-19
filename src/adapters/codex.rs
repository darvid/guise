use super::{Adapter, AuthStatus, ContextData, Kind, Plan, Resource};
use crate::config::Paths;
use anyhow::{Context, Result, ensure};
use std::{path::PathBuf, process::Command};

pub(super) struct Codex;

impl Adapter for Codex {
    fn id(&self) -> &'static str {
        "codex"
    }
    fn executables(&self) -> &'static [&'static str] {
        &["codex"]
    }
    fn settings(&self) -> &'static [&'static str] {
        &[]
    }
    fn opt_in(&self) -> bool {
        false
    }
    fn resources(&self) -> &'static [Resource] {
        const ITEMS: &[Resource] = &[
            Resource::new("instructions", ".codex", "AGENTS.md", Kind::File),
            Resource::new("rules", ".codex", "rules", Kind::Directory),
            Resource::new("skills", ".codex", "skills", Kind::Directory),
            Resource::new("config", ".codex", "config.toml", Kind::File),
        ];
        ITEMS
    }
    fn keys(&self) -> &'static [&'static str] {
        &[
            "CODEX_HOME",
            "CODEX_API_KEY",
            "CODEX_ACCESS_TOKEN",
            "OPENAI_API_KEY",
            "OPENAI_BASE_URL",
            "OPENAI_ORG_ID",
            "OPENAI_ORGANIZATION",
            "OPENAI_PROJECT_ID",
        ]
    }
    fn directory(&self, paths: &Paths, name: &str) -> PathBuf {
        paths.home.join(format!(".codex-{name}"))
    }
    fn protected(&self) -> &'static [&'static str] {
        &["auth.json"]
    }
    fn configure(&self, _: &Paths, ctx: &mut ContextData) -> Result<()> {
        let settings = ctx.dir.join("config.toml");
        ensure!(
            !settings.is_symlink() || settings.is_file(),
            "Codex settings link must point to a regular file: {}",
            settings.display()
        );
        Ok(())
    }
    fn environment(&self, ctx: &ContextData, plan: &mut Plan) -> Result<()> {
        plan.put(
            "CODEX_HOME",
            ctx.dir.to_str().context("non-UTF8 Codex path")?,
        );
        Ok(())
    }
    fn login(&self) -> &'static [&'static str] {
        &["login"]
    }
    fn auth_status(&self, cmd: &mut Command) -> Option<AuthStatus> {
        let out = crate::execution::probe(cmd.args(["login", "status"]))?;
        // Codex writes status to stderr. Exit 1 can also mean a probe error.
        let lines = out
            .stderr
            .split(|b| *b == b'\n')
            .chain(out.stdout.split(|b| *b == b'\n'));
        for line in lines {
            match (out.status.code(), line.trim_ascii()) {
                (Some(0), msg) if msg.starts_with(b"Logged in ") => {
                    return Some(AuthStatus::SignedIn { email: None });
                }
                (Some(1), b"Not logged in") => return Some(AuthStatus::SignedOut),
                _ => continue,
            }
        }
        None
    }
    fn diagnostic(&self, _: &ContextData) -> String {
        "native credential storage · isolation unverified".into()
    }
}
