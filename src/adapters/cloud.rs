use super::{Adapter, AuthStatus, ContextData, Plan};
use crate::{config::Paths, execution::probe};
use anyhow::{Result, ensure};
use std::{ffi::OsString, path::PathBuf, process::Command};

pub(super) struct Aws;
impl Adapter for Aws {
    fn id(&self) -> &'static str {
        "aws"
    }
    fn executables(&self) -> &'static [&'static str] {
        &["aws"]
    }
    fn directory(&self, p: &Paths, n: &str) -> PathBuf {
        p.home.join(format!(".aws-{n}"))
    }
    fn protected(&self) -> &'static [&'static str] {
        &[
            "config",
            "credentials",
            "login",
            "cli-home",
            "cli-home/.aws",
            "cli-home/.aws/sso",
            "cli-home/.aws/cli",
            "cli-home/.aws/cli/cache",
            "cli-home/.aws/sso/cache",
        ]
    }
    fn settings(&self) -> &'static [&'static str] {
        &["profile", "region", "account"]
    }
    fn keys(&self) -> &'static [&'static str] {
        &[
            "AWS_CONFIG_FILE",
            "AWS_SHARED_CREDENTIALS_FILE",
            "AWS_PROFILE",
            "AWS_DEFAULT_PROFILE",
            "AWS_REGION",
            "AWS_DEFAULT_REGION",
            "AWS_ACCESS_KEY_ID",
            "AWS_SECRET_ACCESS_KEY",
            "AWS_SESSION_TOKEN",
            "AWS_SECURITY_TOKEN",
            "AWS_ROLE_ARN",
            "AWS_ROLE_SESSION_NAME",
            "AWS_WEB_IDENTITY_TOKEN_FILE",
            "AWS_CONTAINER_CREDENTIALS_FULL_URI",
            "AWS_CONTAINER_CREDENTIALS_RELATIVE_URI",
            "AWS_CONTAINER_AUTHORIZATION_TOKEN",
            "AWS_CONTAINER_AUTHORIZATION_TOKEN_FILE",
            "AWS_LOGIN_CACHE_DIRECTORY",
            "AWS_EC2_METADATA_DISABLED",
            "AWS_ACCOUNT_ID",
            "AWS_ENDPOINT_URL",
            "AWS_ENDPOINT_URL_STS",
            "AWS_CREDENTIAL_FILE",
            "BOTO_CONFIG",
        ]
    }
    fn configure(&self, _: &Paths, c: &mut ContextData) -> Result<()> {
        if let Some(account) = c.option("account") {
            ensure!(
                account.len() == 12 && account.bytes().all(|b| b.is_ascii_digit()),
                "AWS account must be a 12-digit string"
            );
        }
        ensure!(
            !c.value("profile", "default").starts_with('-'),
            "invalid AWS profile"
        );
        Ok(())
    }
    fn environment(&self, c: &ContextData, p: &mut Plan) -> Result<()> {
        p.path("AWS_CONFIG_FILE", &c.dir.join("config"))?;
        p.path("AWS_SHARED_CREDENTIALS_FILE", &c.dir.join("credentials"))?;
        p.path("AWS_LOGIN_CACHE_DIRECTORY", &c.dir.join("login"))?;
        p.put("AWS_EC2_METADATA_DISABLED", "true");
        p.put("BOTO_CONFIG", "/dev/null");
        if let Some(profile) = c.option("profile") {
            p.put("AWS_PROFILE", profile);
        }
        if let Some(region) = c.option("region") {
            p.put("AWS_REGION", region);
            p.put("AWS_DEFAULT_REGION", region);
        }
        Ok(())
    }
    fn setup(&self, c: &ContextData, changes: &mut Vec<String>) -> Result<()> {
        let home = c.dir.join("cli-home");
        if !home.try_exists()? {
            crate::config::private_dir(&home)?;
            changes.push(format!("Created AWS cache home → {}", c.profile));
        }
        Ok(())
    }
    fn dispatch(&self, c: &ContextData, cmd: &mut Command, _: &[OsString]) -> Result<()> {
        // AWS CLI resolves SSO and role caches under ~/.aws, even with AWS_CONFIG_FILE.
        cmd.env("HOME", c.dir.join("cli-home"));
        Ok(())
    }
    fn login_args(&self, c: &ContextData) -> Result<Vec<OsString>> {
        let action = if c.dir.join("config").is_file() {
            ["sso", "login"]
        } else {
            ["configure", "sso"]
        };
        Ok([
            action[0],
            action[1],
            "--profile",
            c.value("profile", "default"),
        ]
        .map(OsString::from)
        .into())
    }
    fn diagnostic(&self, c: &ContextData) -> String {
        format!(
            "{} · {}",
            c.value("profile", "default"),
            c.value("region", "native region")
        )
    }
    fn verify(&self, c: &ContextData, cmd: &mut Command) -> Option<AuthStatus> {
        self.dispatch(c, cmd, &[]).ok()?;
        let out = probe(
            cmd.args([
                "sts",
                "get-caller-identity",
                "--query",
                "Account",
                "--output",
                "text",
                "--no-cli-pager",
            ])
            .env("AWS_CLI_AUTO_PROMPT", "off"),
        )?;
        let account = std::str::from_utf8(&out.stdout).ok()?.trim();
        if !out.status.success()
            || account.len() != 12
            || !account.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        if c.option("account")
            .is_some_and(|expected| expected != account)
        {
            return Some(AuthStatus::Mismatch(account.into()));
        }
        Some(AuthStatus::Verified(account.into()))
    }
}

pub(super) struct Vercel;
impl Adapter for Vercel {
    fn id(&self) -> &'static str {
        "vercel"
    }
    fn executables(&self) -> &'static [&'static str] {
        &["vercel", "vc"]
    }
    fn directory(&self, p: &Paths, n: &str) -> PathBuf {
        p.config.join(format!("vercel-{n}"))
    }
    fn protected(&self) -> &'static [&'static str] {
        &["auth.json", "config.json"]
    }
    fn settings(&self) -> &'static [&'static str] {
        &["scope"]
    }
    fn keys(&self) -> &'static [&'static str] {
        &[
            "VERCEL_TOKEN",
            "VERCEL_ORG_ID",
            "VERCEL_PROJECT_ID",
            "VERCEL_SCOPE",
            "VERCEL_TEAM_ID",
            "VERCEL_OIDC_TOKEN",
            "VERCEL_PROJECT_NAME",
        ]
    }
    fn environment(&self, _: &ContextData, _: &mut Plan) -> Result<()> {
        Ok(())
    }
    fn dispatch(&self, c: &ContextData, cmd: &mut Command, args: &[OsString]) -> Result<()> {
        guard_flags(args, &["--global-config", "-Q", "--token", "-t"])?;
        cmd.arg("--global-config").arg(&c.dir);
        if let Some(scope) = c.option("scope")
            && !args.first().is_some_and(|s| s == "login" || s == "logout")
        {
            guard_flags(args, &["--scope", "--team", "-S"])?;
            cmd.arg("--scope").arg(scope);
        }
        Ok(())
    }
    fn login(&self) -> &'static [&'static str] {
        &["login"]
    }
    fn diagnostic(&self, c: &ContextData) -> String {
        c.value("scope", "native scope").into()
    }
    fn verify(&self, c: &ContextData, cmd: &mut Command) -> Option<AuthStatus> {
        let out = probe(
            cmd.arg("--global-config")
                .arg(&c.dir)
                .arg("whoami")
                .env("CI", "1")
                .env("VERCEL_TELEMETRY_DISABLED", "1")
                .env("NO_COLOR", "1"),
        )?;
        let user = std::str::from_utf8(&out.stdout).ok()?.trim();
        if !out.status.success()
            || user.is_empty()
            || !user
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return None;
        }
        Some(AuthStatus::Verified(user.into()))
    }
}
fn guard_flags(args: &[OsString], reserved: &[&str]) -> Result<()> {
    for arg in args.iter().take_while(|a| *a != "--") {
        let arg = arg.to_string_lossy();
        for flag in reserved {
            ensure!(
                !(arg == *flag
                    || arg
                        .strip_prefix(flag)
                        .is_some_and(|rest| rest.starts_with('=') || flag.len() == 2)),
                "{flag} conflicts with the selected profile"
            );
        }
    }
    Ok(())
}

pub(super) struct Kubectl;
impl Adapter for Kubectl {
    fn id(&self) -> &'static str {
        "kubectl"
    }
    fn executables(&self) -> &'static [&'static str] {
        &["kubectl"]
    }
    fn directory(&self, p: &Paths, n: &str) -> PathBuf {
        p.home.join(format!(".kube-{n}"))
    }
    fn protected(&self) -> &'static [&'static str] {
        &["config", "cache"]
    }
    fn settings(&self) -> &'static [&'static str] {
        &["context", "namespace"]
    }
    fn keys(&self) -> &'static [&'static str] {
        &[
            "KUBECONFIG",
            "KUBERNETES_MASTER",
            "KUBERNETES_SERVICE_HOST",
            "KUBERNETES_SERVICE_PORT",
            "KUBECTL_KUBERC",
            "KUBERC",
        ]
    }
    fn environment(&self, c: &ContextData, p: &mut Plan) -> Result<()> {
        let file = c.dir.join("config");
        ensure!(
            !file.as_os_str().as_encoded_bytes().contains(&b':'),
            "invalid KUBECONFIG path"
        );
        p.path("KUBECONFIG", &file)?;
        p.put("KUBECTL_KUBERC", "false");
        Ok(())
    }
    fn dispatch(&self, c: &ContextData, cmd: &mut Command, args: &[OsString]) -> Result<()> {
        guard_flags(
            args,
            &[
                "--kubeconfig",
                "--cache-dir",
                "--user",
                "--token",
                "--server",
                "--cluster",
            ],
        )?;
        cmd.arg("--cache-dir").arg(c.dir.join("cache"));
        if let Some(context) = c.option("context") {
            guard_flags(args, &["--context"])?;
            cmd.arg("--context").arg(context);
        }
        if let Some(ns) = c.option("namespace") {
            guard_flags(args, &["--namespace", "-n"])?;
            cmd.arg("--namespace").arg(ns);
        }
        Ok(())
    }
    fn login_unavailable(&self) -> Option<&'static str> {
        Some(
            "kubectl has no generic login; use your cluster provider to populate the profile's KUBECONFIG",
        )
    }
    fn diagnostic(&self, c: &ContextData) -> String {
        if !c.dir.join("config").is_file() {
            return "missing kubeconfig".into();
        }
        format!(
            "{} · {}",
            c.value("context", "current context"),
            c.value("namespace", "context namespace")
        )
    }
    fn verify(&self, c: &ContextData, cmd: &mut Command) -> Option<AuthStatus> {
        if !c.dir.join("config").is_file() {
            return None;
        }
        self.dispatch(c, cmd, &[]).ok()?;
        let out = probe(cmd.args([
            "auth",
            "whoami",
            "-o",
            "jsonpath={.status.userInfo.username}",
            "--request-timeout=4s",
        ]))?;
        let user = std::str::from_utf8(&out.stdout).ok()?.trim();
        if !out.status.success()
            || user.is_empty()
            || user.chars().any(char::is_control)
            || user == "system:anonymous"
        {
            return None;
        }
        Some(AuthStatus::Verified(user.into()))
    }
}
