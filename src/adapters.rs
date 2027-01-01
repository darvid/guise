use crate::config::{Paths, Profile, private_dir};
use anyhow::{Context, Result, ensure};
use shared_link::{Kind, Resource, SharedLink};
use std::ffi::OsString;
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fs::File,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
};

pub struct ContextData<'a> {
    pub dir: PathBuf,
    home: &'a Path,
    pub profile: &'a str,
    storage: &'a str,
    enabled: &'a [String],
    options: Option<&'a toml::Table>,
}
impl ContextData<'_> {
    fn value<'b>(&'b self, key: &str, default: &'b str) -> &'b str {
        self.option(key).unwrap_or(default)
    }
    pub(crate) fn flag(&self, key: &str) -> bool {
        self.options
            .and_then(|opts| opts.get(key))
            .and_then(toml::Value::as_bool)
            .unwrap_or(false)
    }
    pub(crate) fn option(&self, key: &str) -> Option<&str> {
        self.options?.get(key)?.as_str()
    }
}
pub enum AuthStatus {
    SignedIn { email: Option<String> },
    SignedOut,
    Configured,
    Verified(String),
}

pub trait Adapter: Sync {
    fn id(&self) -> &'static str;
    fn executables(&self) -> &'static [&'static str];
    fn keys(&self) -> &'static [&'static str];
    fn settings(&self) -> &'static [&'static str] {
        &[]
    }
    fn setup_inherited(&self) -> bool {
        false
    }
    fn runtime_setting(&self, key: &str) -> bool {
        self.settings().contains(&key)
    }
    fn directory(&self, paths: &Paths, n: &str) -> PathBuf;
    fn resources(&self) -> &'static [Resource] {
        &[]
    }
    fn opt_in(&self) -> bool {
        true
    }
    fn managed(&self, c: &crate::config::Config) -> bool {
        !self.opt_in()
            || c.profiles
                .values()
                .any(|p| p.tools.iter().any(|id| id == self.id()))
    }
    fn protected(&self) -> &'static [&'static str] {
        &[]
    }
    fn dispatch(&self, _: &ContextData, _: &mut Command, _: &[OsString]) -> Result<()> {
        Ok(())
    }
    fn verify(&self, _: &ContextData, cmd: &mut Command) -> Option<AuthStatus> {
        self.auth_status(cmd)
    }
    fn adc_login(&self) -> Option<&'static [&'static str]> {
        None
    }
    fn can_bootstrap_adc(&self, args: &[OsString]) -> bool {
        self.adc_login()
            .is_some_and(|adc| args == adc || args == self.login())
    }
    fn login_unavailable(&self) -> Option<&'static str> {
        None
    }
    fn login_args(&self, _: &ContextData) -> Result<Vec<OsString>> {
        if let Some(reason) = self.login_unavailable() {
            anyhow::bail!("{reason}");
        }
        Ok(self.login().iter().map(OsString::from).collect())
    }
    fn context<'a>(&self, paths: &'a Paths, n: &'a str, p: &'a Profile) -> Result<ContextData<'a>> {
        let options = p.options.get(self.id());
        if let Some(options) = options {
            for (k, v) in options {
                ensure!(
                    (self.id() == "git" && k == "inherit_global" && v.is_bool())
                        || (k.strip_prefix("share_")
                        .is_some_and(|key| self.resources().iter().any(|r| r.name == key))
                        && v.is_bool())
                        || (k != "inherit_global" && self.settings().contains(&k.as_str())
                            && v.as_str()
                                .is_some_and(|s| !s.is_empty() && !s.chars().any(char::is_control))),
                    "invalid {} setting: {k}",
                    self.id()
                );
            }
        }
        let mut ctx = ContextData {
            dir: self.directory(paths, p.tool_storage(n, self.id())),
            storage: p.tool_storage(n, self.id()),
            home: &paths.home,
            profile: n,
            enabled: &p.tools,
            options,
        };
        self.configure(paths, &mut ctx)?;
        ensure!(
            !ctx.dir.is_symlink(),
            "refusing linked directory {}",
            ctx.dir.display()
        );
        for file in self.protected() {
            check_protected(&ctx.dir.join(file))?;
        }
        Ok(ctx)
    }
    fn configure(&self, _: &Paths, _: &mut ContextData) -> Result<()> {
        Ok(())
    }
    fn provision(&self, c: &ContextData) -> Result<Vec<String>> {
        let created = !c.dir.try_exists()?;
        private_dir(&c.dir)?;
        let mut changes = Vec::new();
        if created {
            changes.push(format!("Created {} directory → {}", self.id(), c.profile));
        }
        let links: Vec<_> = self
            .resources()
            .iter()
            .filter(|r| r.kind.is_link())
            .map(|r| SharedLink::new(c, r))
            .collect();
        for link in &links {
            link.validate()?;
        }
        for spec in self.resources() {
            if let Kind::Setting { key, validate } = spec.kind {
                shared_setting::reconcile(c, spec, key, validate, Some(&mut changes))?;
            }
        }
        self.setup(c, &mut changes)?;
        for link in links {
            link.sync(c.profile, &mut changes)?;
        }
        Ok(changes)
    }
    fn prepare_share(&self, ctx: &ContextData, name: &str) -> Result<()> {
        if let Some(resource) = self
            .resources()
            .iter()
            .find(|r| r.name == name && r.kind.is_link())
        {
            SharedLink::new(ctx, resource).prepare(ctx)?;
        }
        Ok(())
    }
    fn setup(&self, _: &ContextData, _: &mut Vec<String>) -> Result<()> {
        Ok(())
    }
    fn environment(&self, c: &ContextData, plan: &mut Plan) -> Result<()>;
    fn login(&self) -> &'static [&'static str] {
        &[]
    }
    fn diagnostic(&self, c: &ContextData) -> String;
    fn auth_status(&self, _: &mut Command) -> Option<AuthStatus> {
        Some(AuthStatus::Configured)
    }
    fn adc_present(&self, _: &ContextData) -> Option<bool> {
        None
    }
}
mod agents;
mod claude_sharing;
mod cloud;
mod codex;
mod developer;
mod shared_link;
mod shared_setting;
pub const TOOLS: &[&dyn Adapter] = &[
    &Claude,
    &codex::Codex,
    &Gcloud,
    &developer::Github,
    &developer::Git,
    &cloud::Aws,
    &cloud::Vercel,
    &agents::Pi,
    &agents::Gemini,
    &cloud::Kubectl,
];
pub fn get(id: &str) -> Result<&'static dyn Adapter> {
    TOOLS
        .iter()
        .copied()
        .find(|t| t.id() == id)
        .with_context(|| format!("unknown tool: {id}"))
}
// CLI aliases never become storage keys. Config parsing still uses get().
pub fn tool_names(tool: &dyn Adapter) -> impl Iterator<Item = &'static str> {
    let id = tool.id();
    std::iter::once(id).chain(
        tool.executables()
            .iter()
            .copied()
            .filter(move |name| *name != id),
    )
}

pub fn cli_id(name: &str) -> Result<&'static str> {
    Ok(cli_tool(name)?.id())
}

pub fn cli_tool(name: &str) -> Result<&'static dyn Adapter> {
    for &tool in TOOLS {
        if tool.id() == name || tool.executables().contains(&name) {
            return Ok(tool);
        }
    }
    let suggestion = TOOLS
        .iter()
        .flat_map(|t| tool_names(*t))
        .filter(|candidate| name.len().abs_diff(candidate.len()) <= 1)
        .find(|candidate| strsim::osa_distance(name, candidate) == 1);
    if let Some(close) = suggestion {
        anyhow::bail!("unknown tool: {name}. Did you mean {close}?");
    }
    anyhow::bail!("unknown tool: {name}")
}

pub fn disabled(tool: &dyn Adapter, target: &str) -> anyhow::Error {
    let bin = tool.executables()[0];
    let profile = target.trim_end_matches(':');
    let login = if tool.login_unavailable().is_none() {
        format!("\n  Sign in if needed: guise login {target} {bin}")
    } else {
        String::new()
    };
    anyhow::anyhow!("{bin} is not enabled for {target}\n  Enable: guise add {profile} {bin}{login}")
}

pub fn by_bin(bin: &str) -> Option<&'static dyn Adapter> {
    TOOLS
        .iter()
        .copied()
        .find(|t| t.executables().contains(&bin))
}
pub fn check_share(ctx: &ContextData, spec: &Resource) -> Result<()> {
    if !ctx.flag(&format!("share_{}", spec.name)) {
        return Ok(());
    }
    match spec.kind {
        Kind::Import => return claude_sharing::check_import(ctx),
        Kind::Setting { key, validate } => {
            return shared_setting::reconcile(ctx, spec, key, validate, None);
        }
        Kind::File | Kind::Directory => {}
    }
    SharedLink::new(ctx, spec).validate()?;
    ensure!(
        ctx.dir.join(spec.file).is_symlink(),
        "missing shared link · run guise init"
    );
    Ok(())
}

fn check_protected(path: &Path) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    let metadata = match path.symlink_metadata() {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e).with_context(|| format!("cannot inspect {}", path.display())),
    };
    ensure!(
        !metadata.is_symlink() && (!metadata.is_file() || metadata.nlink() == 1),
        "refusing linked credential or configuration path: {} · restore a private copy before continuing",
        path.display()
    );
    Ok(())
}

pub fn valid_key(k: &str) -> bool {
    !k.is_empty()
        && k.bytes()
            .enumerate()
            .all(|(i, b)| b.is_ascii_alphabetic() || b == b'_' || (i > 0 && b.is_ascii_digit()))
}
pub fn allowed(k: &str) -> bool {
    valid_key(k)
        && ![
            "TOKEN",
            "SECRET",
            "PASSWORD",
            "API_KEY",
            "CREDENTIALS",
            "PRIVATE_KEY",
        ]
        .iter()
        .any(|suffix| k.to_ascii_uppercase().ends_with(suffix))
        && !matches!(
            k,
            "HOME"
                | "PATH"
                | "PWD"
                | "OLDPWD"
                | "IFS"
                | "ENV"
                | "SHELLOPTS"
                | "PROMPT_COMMAND"
                | "PS1"
                | "PS4"
                | "CDPATH"
                | "ZDOTDIR"
                | "argv"
                | "path"
                | "status"
                | "code"
                | "dir"
                | "RANDOM"
                | "UID"
                | "EUID"
                | "PPID"
                | "readonly"
                | "SHLVL"
                | "LINENO"
                | "SECONDS"
                | "fish_function_path"
        )
        && ![
            "GUISE_",
            "_guise",
            "XDG_",
            "BASH",
            "LD_",
            "DYLD_",
            "CLOUDSDK_",
            "ANTHROPIC_",
            "CLAUDE_",
        ]
        .iter()
        .any(|s| k.starts_with(s))
        && !TOOLS.iter().any(|t| t.keys().contains(&k))
}
pub fn managed() -> BTreeSet<String> {
    env::var("GUISE_MANAGED_ENV")
        .unwrap_or_default()
        .split(':')
        .filter(|k| allowed(k) || TOOLS.iter().any(|t| t.keys().contains(k)))
        .map(str::to_owned)
        .collect()
}
#[derive(Default)]
pub struct Plan {
    pub set: BTreeMap<String, String>,
    pub unset: BTreeSet<String>,
    pub fallback_risk: Option<String>,
}
impl Plan {
    fn path(&mut self, key: &str, path: &Path) -> Result<()> {
        self.put(key, path.to_str().context("non-UTF8 tool directory")?);
        Ok(())
    }
    fn put(&mut self, k: &str, v: &str) {
        self.unset.remove(k);
        self.set.insert(k.into(), v.into());
    }
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.set.keys().chain(self.unset.iter())
    }
    pub fn build(paths: &Paths, selected: Option<(&str, &Profile)>) -> Result<Self> {
        let mut plan = Self::default();
        if let Some((n, p)) = selected {
            plan.set = p.env.clone();
            for id in &p.tools {
                let t = get(id)?;
                plan.unset.extend(t.keys().iter().map(|s| s.to_string()));
            }
            for id in &p.tools {
                let t = get(id)?;
                let ctx = t.context(paths, n, p)?;
                t.environment(&ctx, &mut plan)?;
            }
        }
        Ok(plan)
    }
    pub fn apply(&self, cmd: &mut Command, profile: Option<&str>) {
        for k in managed().iter().chain(&self.unset) {
            cmd.env_remove(k);
        }
        cmd.envs(&self.set).env(
            "GUISE_MANAGED_ENV",
            self.keys().cloned().collect::<Vec<_>>().join(":"),
        );
        if let Some(n) = profile {
            let (profile, environment) = crate::config::parts(n);
            cmd.env("GUISE_ACTIVE_PROFILE", profile)
                .env("GUISE_ACTIVE_TARGET", n);
            if let Some(e) = environment {
                cmd.env("GUISE_ACTIVE_ENVIRONMENT", e);
            } else {
                cmd.env_remove("GUISE_ACTIVE_ENVIRONMENT");
            }
        } else {
            cmd.env_remove("GUISE_ACTIVE_PROFILE")
                .env_remove("GUISE_ACTIVE_TARGET")
                .env_remove("GUISE_ACTIVE_ENVIRONMENT");
        }
    }
}
struct Claude;
impl Adapter for Claude {
    fn id(&self) -> &'static str {
        "claude"
    }
    fn executables(&self) -> &'static [&'static str] {
        &["claude"]
    }
    fn settings(&self) -> &'static [&'static str] {
        &["config_dir", "account"]
    }
    fn runtime_setting(&self, key: &str) -> bool {
        key == "account"
    }
    fn opt_in(&self) -> bool {
        false
    }
    fn resources(&self) -> &'static [Resource] {
        const ITEMS: &[Resource] = &[
            Resource::new("instructions", ".claude", "CLAUDE.md", Kind::Import),
            Resource::new("rules", ".claude", "rules", Kind::Directory),
            Resource::new("skills", ".claude", "skills", Kind::Directory),
            Resource::new("plugins", ".claude", "plugins", Kind::Directory),
            Resource::new("settings", ".claude", "settings.json", Kind::File),
            Resource::new(
                "statusline",
                ".claude",
                "settings.json",
                Kind::Setting {
                    key: "statusLine",
                    validate: claude_sharing::valid_statusline,
                },
            ),
        ];
        ITEMS
    }
    fn setup(&self, ctx: &ContextData, changes: &mut Vec<String>) -> Result<()> {
        claude_sharing::sync(ctx, changes)
    }
    fn keys(&self) -> &'static [&'static str] {
        &[
            "CLAUDE_CONFIG_DIR",
            // Claude can select a separate keychain entry independently of the config root.
            "CLAUDE_SECURESTORAGE_CONFIG_DIR",
            "CLAUDE_CODE_USER_EMAIL",
            "CLAUDE_CODE_ACCOUNT_UUID",
            "CLAUDE_CODE_ORGANIZATION_UUID",
            "CLAUDE_CODE_OAUTH_REFRESH_TOKEN",
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "ANTHROPIC_BASE_URL",
            "CLAUDE_CODE_USE_BEDROCK",
            "CLAUDE_CODE_USE_VERTEX",
            "CLAUDE_CODE_USE_FOUNDRY",
            "CLAUDE_CODE_OAUTH_TOKEN_FILE_DESCRIPTOR",
            "CLAUDE_CODE_API_KEY_FILE_DESCRIPTOR",
        ]
    }
    fn protected(&self) -> &'static [&'static str] {
        &[".credentials.json", ".claude.json"]
    }
    fn directory(&self, p: &Paths, n: &str) -> PathBuf {
        p.home.join(format!(".claude-{n}"))
    }
    fn configure(&self, p: &Paths, c: &mut ContextData) -> Result<()> {
        if let Some(raw) = c.option("config_dir") {
            let dir = p.expand(Path::new(raw))?;
            ensure!(
                !dir.components()
                    .any(|x| x == std::path::Component::ParentDir)
                    && dir.starts_with(&p.home)
                    && dir != p.home
                    && !dir.starts_with(p.home.join(".claude"))
                    && !dir.starts_with(p.home.join(".codex"))
                    && !dir.starts_with(p.config.join("gcloud")),
                "unsafe config_dir"
            );
            let mut parent = dir.as_path();
            while parent != p.home {
                ensure!(!parent.is_symlink(), "linked config_dir");
                parent = parent.parent().context("invalid config_dir")?;
            }
            c.dir = dir;
        }
        Ok(())
    }
    fn environment(&self, c: &ContextData, p: &mut Plan) -> Result<()> {
        p.put(
            "CLAUDE_CONFIG_DIR",
            c.dir.to_str().context("non-UTF8 Claude path")?,
        );
        Ok(())
    }
    fn login(&self) -> &'static [&'static str] {
        &["auth", "login"]
    }
    fn auth_status(&self, cmd: &mut Command) -> Option<AuthStatus> {
        let out = crate::execution::probe(
            cmd.args(["auth", "status", "--json"])
                .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
                .env("DISABLE_AUTOUPDATER", "1"),
        )?;
        let value: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
        let logged_in = value.get("loggedIn")?.as_bool()?;
        // Claude also returns exit code 1 for an explicit signed-out response.
        match (out.status.code(), logged_in) {
            (Some(0), true) => {
                let email = value
                    .get("email")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| {
                        s.contains('@') && !s.chars().any(|c| c.is_control() || c.is_whitespace())
                    })
                    .map(str::to_owned);
                Some(AuthStatus::SignedIn { email })
            }
            (Some(0 | 1), false) => Some(AuthStatus::SignedOut),
            _ => None,
        }
    }
    fn diagnostic(&self, _: &ContextData) -> String {
        "keychain isolation unverified".into()
    }
}
struct Gcloud;
impl Gcloud {
    fn configuration(c: &ContextData) -> String {
        c.option("configuration")
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let n = c.storage.replace(['_', '.'], "-");
                if n.starts_with(|x: char| x.is_ascii_digit()) {
                    format!("guise-{n}")
                } else {
                    n
                }
            })
    }
    fn file(c: &ContextData) -> PathBuf {
        c.dir
            .join("configurations")
            .join(format!("config_{}", Self::configuration(c)))
    }
    fn adc(c: &ContextData) -> PathBuf {
        c.dir.join("application_default_credentials.json")
    }
}
impl Adapter for Gcloud {
    fn setup_inherited(&self) -> bool {
        true
    }
    fn protected(&self) -> &'static [&'static str] {
        &[
            "credentials.db",
            "access_tokens.db",
            "legacy_credentials",
            "application_default_credentials.json",
            "configurations",
            "active_config",
        ]
    }
    fn adc_login(&self) -> Option<&'static [&'static str]> {
        Some(&["auth", "application-default", "login"])
    }
    fn opt_in(&self) -> bool {
        false
    }
    fn id(&self) -> &'static str {
        "gcloud"
    }
    fn executables(&self) -> &'static [&'static str] {
        &["gcloud"]
    }
    fn settings(&self) -> &'static [&'static str] {
        &[
            "project",
            "configuration",
            "account",
            "region",
            "zone",
            "impersonate",
        ]
    }
    fn keys(&self) -> &'static [&'static str] {
        &[
            "CLOUDSDK_CONFIG",
            "CLOUDSDK_ACTIVE_CONFIG_NAME",
            "CLOUDSDK_CORE_ACCOUNT",
            "CLOUDSDK_COMPUTE_REGION",
            "CLOUDSDK_COMPUTE_ZONE",
            "CLOUDSDK_CORE_PROJECT",
            "CLOUDSDK_AUTH_CREDENTIAL_FILE_OVERRIDE",
            "CLOUDSDK_AUTH_ACCESS_TOKEN",
            "CLOUDSDK_AUTH_ACCESS_TOKEN_FILE",
            "CLOUDSDK_AUTH_IMPERSONATE_SERVICE_ACCOUNT",
            "CLOUDSDK_AUTH_LOGIN_CONFIG_FILE",
            "GOOGLE_APPLICATION_CREDENTIALS",
            "GOOGLE_CLOUD_PROJECT",
            "GCLOUD_PROJECT",
            "GOOGLE_CLOUD_QUOTA_PROJECT",
        ]
    }
    fn directory(&self, p: &Paths, n: &str) -> PathBuf {
        p.config.join(format!("gcloud-{n}"))
    }
    fn configure(&self, _: &Paths, c: &mut ContextData) -> Result<()> {
        let n = Self::configuration(c);
        ensure!(
            n.as_bytes()[0].is_ascii_lowercase()
                && n.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
            "invalid gcloud configuration; use [a-z][-a-z0-9]*"
        );
        check_protected(&Self::file(c))
    }
    fn setup(&self, c: &ContextData, changes: &mut Vec<String>) -> Result<()> {
        let file = Self::file(c);
        private_dir(file.parent().unwrap())?;
        // A native named configuration starts as an empty INI. Never truncate one.
        match File::options()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&file)
        {
            Ok(_) => changes.push(format!("Created gcloud configuration → {}", c.profile)),
            Err(e)
                if e.kind() == std::io::ErrorKind::AlreadyExists
                    && file.is_file()
                    && !file.is_symlink() => {}
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }
    fn environment(&self, c: &ContextData, p: &mut Plan) -> Result<()> {
        let adc = Self::adc(c);
        p.put(
            "CLOUDSDK_CONFIG",
            c.dir.to_str().context("non-UTF8 gcloud path")?,
        );
        p.put("CLOUDSDK_ACTIVE_CONFIG_NAME", &Self::configuration(c));
        for (key, var) in [
            ("project", "CLOUDSDK_CORE_PROJECT"),
            ("account", "CLOUDSDK_CORE_ACCOUNT"),
            ("region", "CLOUDSDK_COMPUTE_REGION"),
            ("zone", "CLOUDSDK_COMPUTE_ZONE"),
            ("impersonate", "CLOUDSDK_AUTH_IMPERSONATE_SERVICE_ACCOUNT"),
        ] {
            if let Some(v) = c.option(key) {
                p.put(var, v);
            }
        }
        if adc.try_exists()? {
            ensure!(adc.is_file(), "invalid ADC file");
            p.put(
                "GOOGLE_APPLICATION_CREDENTIALS",
                adc.to_str().context("invalid ADC path")?,
            );
        } else {
            // Some SDKs ignore CLOUDSDK_CONFIG and inspect the default file.
            let paths = Paths::new()?;
            for root in [paths.home.join(".config"), paths.config] {
                if root
                    .join("gcloud/application_default_credentials.json")
                    .try_exists()?
                {
                    p.fallback_risk = Some(format!(
                        "profile has no ADC but default ADC exists; SDKs may use another identity. Run guise login {} gcloud --adc",
                        c.profile
                    ));
                }
            }
        }
        Ok(())
    }
    fn login(&self) -> &'static [&'static str] {
        &["auth", "login"]
    }
    fn auth_status(&self, cmd: &mut Command) -> Option<AuthStatus> {
        let out = crate::execution::probe(
            cmd.args([
                "auth",
                "list",
                "--filter=status:ACTIVE",
                "--format=json(status,account)",
                "--quiet",
            ])
            .env("CLOUDSDK_CORE_DISABLE_USAGE_REPORTING", "true")
            .env("CLOUDSDK_COMPONENT_MANAGER_DISABLE_UPDATE_CHECK", "true"),
        )?;
        if !out.status.success() {
            return None;
        }
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).ok()?;
        if rows.is_empty() {
            return Some(AuthStatus::SignedOut);
        }
        let mut active = rows.iter().filter(|r| r["status"] == "ACTIVE");
        let r = active.next()?;
        if active.next().is_some() {
            return None;
        }
        Some(AuthStatus::SignedIn {
            email: r["account"]
                .as_str()
                .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
                .map(str::to_owned),
        })
    }
    fn adc_present(&self, c: &ContextData) -> Option<bool> {
        Some(Self::adc(c).is_file())
    }
    fn diagnostic(&self, c: &ContextData) -> String {
        format!(
            "configuration {} ({}), ADC {}",
            Self::configuration(c),
            if Self::file(c).is_file() {
                "present"
            } else {
                "missing"
            },
            if Self::adc(c).is_file() {
                "present"
            } else {
                "missing; SDK fallback possible"
            }
        )
    }
}
