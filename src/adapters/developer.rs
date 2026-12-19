use super::{Adapter, AuthStatus, ContextData, Plan};
use crate::{config::Paths, execution::probe};
use anyhow::{Result, ensure};
use std::{ffi::OsString, path::PathBuf, process::Command};

pub(super) struct Github;
impl Adapter for Github {
    fn id(&self) -> &'static str {
        "github"
    }
    fn executables(&self) -> &'static [&'static str] {
        &["gh"]
    }
    fn settings(&self) -> &'static [&'static str] {
        &["host", "account"]
    }
    fn keys(&self) -> &'static [&'static str] {
        &[
            "GH_CONFIG_DIR",
            "GH_HOST",
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "GH_ENTERPRISE_TOKEN",
            "GITHUB_ENTERPRISE_TOKEN",
            "GH_REPO",
            "GH_USER",
        ]
    }
    fn protected(&self) -> &'static [&'static str] {
        &["hosts.yml", "config.yml", "gitconfig"]
    }
    fn directory(&self, p: &Paths, n: &str) -> PathBuf {
        p.config.join(format!("gh-{n}"))
    }
    fn configure(&self, _: &Paths, c: &mut ContextData) -> Result<()> {
        let host = c.value("host", "github.com");
        ensure!(
            !host.starts_with('-')
                && host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)),
            "invalid GitHub host"
        );
        Ok(())
    }
    fn environment(&self, c: &ContextData, p: &mut Plan) -> Result<()> {
        p.path("GH_CONFIG_DIR", &c.dir)?;
        p.put("GH_HOST", c.value("host", "github.com"));
        Ok(())
    }
    fn dispatch(&self, c: &ContextData, cmd: &mut Command, args: &[OsString]) -> Result<()> {
        // gh can install a Git credential helper during login.
        if !c.enabled.iter().any(|id| id == "git") && args.first().is_some_and(|s| s == "auth") {
            cmd.env("GIT_CONFIG_GLOBAL", c.dir.join("gitconfig"));
        }
        Ok(())
    }
    fn login_args(&self, c: &ContextData) -> Result<Vec<OsString>> {
        Ok([
            "auth",
            "login",
            "--hostname",
            c.value("host", "github.com"),
            "--web",
            "--skip-ssh-key",
        ]
        .map(OsString::from)
        .into())
    }
    fn diagnostic(&self, c: &ContextData) -> String {
        match c.option("account") {
            Some(account) => format!("{} · expected {account}", c.value("host", "github.com")),
            None => c.value("host", "github.com").into(),
        }
    }
    fn verify(&self, c: &ContextData, cmd: &mut Command) -> Option<AuthStatus> {
        let out = probe(
            cmd.args([
                "api",
                "--hostname",
                c.value("host", "github.com"),
                "user",
                "--jq",
                ".login",
            ])
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1"),
        )?;
        if !out.status.success() {
            return None;
        }
        let account = std::str::from_utf8(&out.stdout).ok()?.trim();
        if account.is_empty()
            || !account
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            return None;
        }
        if c.option("account")
            .is_some_and(|expected| !account.eq_ignore_ascii_case(expected))
        {
            return Some(AuthStatus::Mismatch(account.into()));
        }
        Some(AuthStatus::Verified(account.into()))
    }
}

pub(super) struct Git;
impl Adapter for Git {
    fn id(&self) -> &'static str {
        "git"
    }
    fn executables(&self) -> &'static [&'static str] {
        &["git"]
    }
    fn settings(&self) -> &'static [&'static str] {
        &["name", "email", "signing_key", "ssh_identity"]
    }
    fn keys(&self) -> &'static [&'static str] {
        &[
            "GIT_CONFIG_GLOBAL",
            "GIT_AUTHOR_NAME",
            "GIT_AUTHOR_EMAIL",
            "GIT_COMMITTER_NAME",
            "GIT_COMMITTER_EMAIL",
            "EMAIL",
            "GIT_SSH",
            "GIT_SSH_COMMAND",
            "GIT_CONFIG_PARAMETERS",
            "GIT_CONFIG_COUNT",
        ]
    }
    fn protected(&self) -> &'static [&'static str] {
        &["config"]
    }
    fn directory(&self, p: &Paths, n: &str) -> PathBuf {
        p.config.join(format!("git-{n}"))
    }
    fn configure(&self, p: &Paths, c: &mut ContextData) -> Result<()> {
        ensure!(
            c.option("name").is_some() == c.option("email").is_some(),
            "set both git.name and git.email"
        );
        if let Some(identity) = c.option("ssh_identity") {
            p.expand(identity.as_ref())?;
        }
        Ok(())
    }
    fn environment(&self, c: &ContextData, p: &mut Plan) -> Result<()> {
        p.path("GIT_CONFIG_GLOBAL", &c.dir.join("config"))?;
        if let Some(name) = c.option("name") {
            p.put("GIT_AUTHOR_NAME", name);
            p.put("GIT_COMMITTER_NAME", name);
        }
        if let Some(email) = c.option("email") {
            p.put("GIT_AUTHOR_EMAIL", email);
            p.put("GIT_COMMITTER_EMAIL", email);
        }
        if let Some(identity) = c.option("ssh_identity") {
            let path = if let Some(rest) = identity.strip_prefix("~/") {
                c.home.join(rest)
            } else {
                PathBuf::from(identity)
            };
            let quoted = path.to_string_lossy().replace('\'', "'\\''");
            p.put(
                "GIT_SSH_COMMAND",
                &format!("ssh -o IdentitiesOnly=yes -i '{quoted}'"),
            );
        }
        Ok(())
    }
    fn dispatch(&self, c: &ContextData, cmd: &mut Command, _: &[OsString]) -> Result<()> {
        cmd.args(["-c", "user.useConfigOnly=true"]);
        if let (Some(name), Some(email)) = (c.option("name"), c.option("email")) {
            cmd.arg("-c")
                .arg(format!("user.name={name}"))
                .arg("-c")
                .arg(format!("user.email={email}"));
        }
        if let Some(key) = c.option("signing_key") {
            cmd.args(["-c", "gpg.format=ssh", "-c", "commit.gpgsign=true", "-c"])
                .arg(format!("user.signingkey={key}"));
        }
        if c.enabled.iter().any(|id| id == "github") {
            // Reset inherited HTTPS helpers for this host only. Leave SSH to the agent.
            let host = cmd
                .get_envs()
                .find(|(k, _)| *k == "GH_HOST")
                .and_then(|(_, v)| v)
                .and_then(|v| v.to_str())
                .unwrap_or("github.com");
            let key = format!("credential.https://{host}.helper");
            cmd.arg("-c")
                .arg(format!("{key}="))
                .arg("-c")
                .arg(format!("{key}=!gh auth git-credential"));
        }
        Ok(())
    }
    fn login_unavailable(&self) -> Option<&'static str> {
        Some(
            "Git has no login command; configure your profile's Git identity and use guise login github for GitHub",
        )
    }
    fn diagnostic(&self, c: &ContextData) -> String {
        c.value("email", "profile gitconfig").into()
    }
}
