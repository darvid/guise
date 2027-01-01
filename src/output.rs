use crate::{
    adapters,
    config::{Config, Mode, Paths, Selection},
    execution,
};
use anyhow::Result;
use serde_json::json;
use std::{
    env,
    io::{self, IsTerminal},
    path::Path,
};

fn style(code: &str, text: &str) -> String {
    style_for(io::stdout().is_terminal(), code, text)
}

fn style_for(terminal: bool, code: &str, text: &str) -> String {
    if terminal && env::var_os("NO_COLOR").is_none() && env::var("TERM").as_deref() != Ok("dumb") {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.into()
    }
}
pub fn statusline_path(paths: &Paths, file: &Path) -> String {
    shorten_path(&path(paths, file).replace(char::is_control, "?"))
}

fn shorten_path(path: &str) -> String {
    use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
    const LIMIT: usize = 32;
    if path.width() <= LIMIT {
        return path.to_owned();
    }

    let prefix = if path.starts_with("~/") {
        "~/…"
    } else {
        "/…"
    };
    let mut remaining = LIMIT - prefix.width();
    let mut start = path.len();
    for (i, ch) in path.char_indices().rev() {
        let width = ch.width().unwrap_or(0);
        if width > remaining {
            break;
        }
        remaining -= width;
        start = i;
    }
    // Keep whole trailing components, unless even the basename is too wide.
    let tail = &path[start..];
    let suffix = tail.find('/').map_or(tail, |i| &tail[i..]);
    format!("{prefix}{suffix}")
}

pub fn statusline(name: &str, reason: &str, tools: &str, color: Option<&str>) -> String {
    // The hook's stdout is captured for evaluation; the line goes to stderr.
    let terminal = io::stderr().is_terminal();
    let paint = |code, text| style_for(terminal, code, text);
    format!(
        "{}  {} {} {} {}",
        paint("2", "guise"),
        paint("36", "→"),
        paint(
            match color {
                Some("red") => "1;31",
                Some("green") => "1;32",
                Some("yellow") => "1;33",
                Some("blue") => "1;34",
                Some("magenta") => "1;35",
                _ => "1;36",
            },
            name
        ),
        paint("2", &format!("({reason})  ·  tools:")),
        paint("32", tools),
    )
}

pub fn success(message: &str) {
    println!("{} {message}", style("32", "✓"));
}
pub fn path(paths: &Paths, p: &Path) -> String {
    match p.strip_prefix(&paths.home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => Path::new("~").join(rest).display().to_string(),
        Err(_) => p.display().to_string(),
    }
}
fn row(label: &str, value: &str) {
    println!("  {}  {value}", style("2", &format!("{label:<10}")));
}
fn source(paths: &Paths, s: &Selection) -> String {
    match s.source.split_once(": ") {
        Some((kind, file)) => format!("{kind} · {}", path(paths, Path::new(file))),
        None => s.source.clone(),
    }
}
pub fn configured_row(id: &str, note: &str) {
    row(id, &format!("configured · {note}"));
}
pub fn auth_row(id: &str, authenticated: Option<bool>, email: Option<&str>, adc: Option<bool>) {
    let (color, state) = match authenticated {
        Some(true) => ("32", "signed in"),
        Some(false) => ("33", "signed out"),
        None => ("2", "unknown"),
    };
    let mut label = if email.is_some() || adc.is_some() {
        style(color, &format!("{state:<10}"))
    } else {
        style(color, state)
    };
    if let Some(email) = email {
        label.push_str(&format!(" · {email}"));
    }
    if let Some(present) = adc {
        label.push_str(&style(
            "2",
            if present {
                " · ADC present"
            } else {
                " · ADC missing"
            },
        ));
    }
    row(id, &label);
}
pub fn status(paths: &Paths, s: &Selection) {
    if let Some(n) = &s.profile {
        println!(
            "{} {}  {}",
            style("32", "●"),
            style("1", n),
            style("2", &source(paths, s))
        );
    } else if s.source == "disabled" {
        println!("Guise is off");
    } else {
        println!("No active profile");
    }
}
pub fn sharing(c: &Config, paths: &Paths) -> Result<()> {
    let active = c.resolve(paths, None)?.profile;
    let mut profiles: Vec<_> = c.profiles.iter().collect();
    profiles.sort_by_key(|(name, _)| active.as_ref() != Some(*name));
    let mut printed = false;
    for (name, p) in profiles {
        let mut heading = false;
        for id in &p.tools {
            let adapter = adapters::get(id)?;
            let fields = adapter.resources();
            if fields.is_empty() {
                continue;
            }
            if !heading {
                if printed {
                    println!();
                }
                if active.as_ref() == Some(name) {
                    print!("{} ", style("32", "●"));
                }
                println!("{}", style("1", name));
                heading = true;
                printed = true;
            }
            println!(
                "  {id}{}",
                if p.inherited(id) { " · inherited" } else { "" }
            );
            for field in fields {
                let resource = field.name;
                let key = format!("share_{resource}");
                let enabled = p
                    .options
                    .get(id)
                    .and_then(|opts| opts.get(&key))
                    .and_then(toml::Value::as_bool)
                    .unwrap_or(false);
                let state = if enabled {
                    style("32", "shared")
                } else {
                    style("2", "not shared")
                };
                println!("    {resource:<14}{state}");
            }
        }
    }
    if !printed {
        println!("No enabled tools support sharing.");
    }
    Ok(())
}
pub fn list(c: &Config, paths: &Paths) {
    if c.profiles.is_empty() {
        println!("No profiles. Run `guise create <name>`.");
        return;
    }
    let active = c.resolve(paths, None).ok().and_then(|s| s.profile);
    let width = c.profiles.keys().map(String::len).max().unwrap_or_default();
    for (n, p) in &c.profiles {
        let mark = if active.as_deref().map(|s| s.trim_end_matches(':')) == Some(n) {
            style("32", "●")
        } else {
            " ".into()
        };
        if p.tools.is_empty() {
            println!("{mark} {n}");
        } else {
            let (parent, key) = crate::config::parts(n);
            let label = if p.explicit_only {
                "  explicit only"
            } else if key.is_some() && c.profiles[parent].default_environment.as_deref() == key {
                "  default"
            } else {
                ""
            };
            println!(
                "{mark} {n:width$}  {}{}",
                style("2", &p.tools.join(" · ")),
                label
            );
        }
    }
}
pub fn tool_scope(p: &crate::config::Profile, id: &str) {
    let mut values = vec![p.scope(id).to_string()];
    for (key, value) in settings(p, id) {
        if let Some(v) = value.as_str() {
            values.push(format!("{key}={v}"));
        }
    }
    println!("    {}", style("2", &values.join(" · ")));
}
pub fn private_setting(key: &str) -> bool {
    matches!(key, "account" | "email" | "name" | "impersonate")
}

pub fn settings(p: &crate::config::Profile, id: &str) -> toml::Table {
    let mut options = p.options.get(id).cloned().unwrap_or_default();
    for (key, value) in &mut options {
        if private_setting(key) {
            *value = toml::Value::String("<redacted>".into());
        }
    }
    options
}

pub fn show(paths: &Paths, c: &Config, n: &str, json_output: bool) -> Result<()> {
    let p = c.profile(n)?;
    if json_output {
        let mut tools = serde_json::Map::new();
        for id in &p.tools {
            let ctx = adapters::get(id)?.context(paths, n, p)?;
            tools.insert(
                id.clone(),
                json!({
                    "storage":p.scope(id), "directory":ctx.dir, "exists":ctx.dir.is_dir(),
                    "settings":settings(p,id)
                }),
            );
        }
        let (profile, environment) = crate::config::parts(n);
        println!(
            "{}",
            json!({
                "schema_version":1, "target":n, "profile":profile,
                "environment":environment, "default_environment":p.default_environment,
                "explicit_only":p.explicit_only, "tools":tools,
                "environment_keys":p.env.keys().collect::<Vec<_>>()
            })
        );
        return Ok(());
    }
    println!("{}", style("1", n));
    if let Some(desc) = &p.description {
        println!("  {desc}");
    }
    for id in &p.tools {
        let ctx = adapters::get(id)?.context(paths, n, p)?;
        row(id, &path(paths, &ctx.dir));
        if p.parent_storage.is_some() {
            tool_scope(p, id);
        }
    }
    Ok(())
}
pub fn explain(paths: &Paths, c: &Config, s: &Selection) -> Result<()> {
    status(paths, s);
    let cwd = env::current_dir()?.canonicalize()?;
    row("directory", &path(paths, &cwd));
    let candidate = |label: &str, description: &str, source: &str| {
        let mark = if source == s.source { " ✓" } else { "" };
        row(label, &format!("{description}{mark}"));
    };
    if s.source == "disabled" {
        candidate("session", "off", "disabled");
    } else if let Ok(n) = env::var("GUISE_SESSION_OVERRIDE") {
        candidate("session", &n, "session");
    }
    if let Some(file) = cwd
        .ancestors()
        .map(|d| d.join("guise.toml"))
        .find(|p| p.exists())
    {
        candidate(
            "project",
            &path(paths, &file),
            &format!("project: {}", file.display()),
        );
    }
    for (k, n) in c.matching_bindings(paths, &cwd)? {
        candidate(
            "binding",
            &format!("{} → {n}", path(paths, Path::new(k))),
            &format!("binding: {k}"),
        );
    }
    if let Some(n) = &c.default {
        candidate("default", n, "default");
    }
    if s.source.starts_with("binding: ") {
        println!("  Selected the deepest matching binding.");
    }
    row(
        "resolver",
        &format!("{:?}", c.settings.resolver).to_lowercase(),
    );
    Ok(())
}
pub fn shell_warnings(paths: &Paths, tool: &dyn adapters::Adapter, plan: &adapters::Plan) {
    for warning in shell_issues(paths, tool, plan) {
        eprintln!("! {warning}");
    }
}
fn shell_issues(paths: &Paths, tool: &dyn adapters::Adapter, plan: &adapters::Plan) -> Vec<String> {
    let mut issues = vec![];
    let bin = tool.executables()[0];
    if !execution::shell_uses_shim(paths, bin) {
        issues.push(format!(
            "PATH bypasses the Guise {bin} shim · check shell activation and run guise reshim"
        ));
    }
    let drift: Vec<_> = tool
        .keys()
        .iter()
        .copied()
        .filter(|key| {
            let actual = env::var_os(key);
            let expected = plan.set.get(*key).map(std::ffi::OsString::from);
            actual != expected && (actual.is_some() || env::var_os("GUISE_SHELL").is_some())
        })
        .collect();
    if !drift.is_empty() {
        issues.push(format!(
            "{bin} shell differs from profile: {} · reapply the profile",
            drift.join(", ")
        ));
    }
    issues
}
// Ask Git to resolve includes. Never execute a project PATH shim or print
// config values, which can contain author details and signing material.
fn git_health(paths: &Paths, ctx: &adapters::ContextData) -> String {
    let inherited = ctx.flag("inherit_global");
    let file = ctx.dir.join("config");
    let missing = if inherited {
        !paths.home.join(".gitconfig").is_file() && !paths.config.join("git/config").is_file()
    } else {
        !file.is_file()
    };
    let mut author = ctx.option("name").is_some();
    let mut signing = ctx.option("signing_key").is_some();
    let mut key = signing;
    let mut ssh = signing;
    if !missing {
        let mut cmd = std::process::Command::new("/usr/bin/git");
        cmd.env_clear()
            .env("HOME", &paths.home)
            .env("XDG_CONFIG_HOME", &paths.config);
        if !inherited {
            cmd.env("GIT_CONFIG_GLOBAL", file);
        }
        cmd.args([
            "config",
            "--global",
            "--includes",
            "--null",
            "--get-regexp",
            "^(user[.](name|email|signingkey)|commit[.]gpgsign|gpg[.]format)$",
        ]);
        let Some(out) =
            execution::probe(&mut cmd).filter(|o| matches!(o.status.code(), Some(0 | 1)))
        else {
            return "Git config unreadable or system Git unavailable".into();
        };
        let mut name = false;
        let mut email = false;
        for field in String::from_utf8_lossy(&out.stdout).split_terminator('\0') {
            let (k, v) = field.split_once('\n').unwrap_or((field, "true"));
            match k {
                "user.name" => name = !v.trim().is_empty(),
                "user.email" => email = !v.trim().is_empty(),
                "user.signingkey" => key = !v.trim().is_empty(),
                "commit.gpgsign" => {
                    signing = matches!(v.to_ascii_lowercase().as_str(), "true" | "yes" | "on" | "1")
                }
                "gpg.format" => ssh = v.eq_ignore_ascii_case("ssh"),
                _ => (),
            }
        }
        author |= name && email;
    }
    let identity = if author {
        "author configured"
    } else {
        "missing author name or email"
    };
    let status = if ctx.option("signing_key").is_some() {
        "SSH signing enabled by shim"
    } else if !signing {
        "automatic signing off"
    } else if ssh && !key {
        "SSH signing enabled, no explicit key"
    } else if ssh {
        "SSH signing enabled"
    } else {
        "automatic signing enabled"
    };
    format!("{identity} · {status}")
}

pub fn doctor(paths: &Paths, c: &Config, s: &Selection, json_output: bool) -> Result<()> {
    let mut rows = vec![];
    let mut warnings = vec![];
    let mut row = |key: &str, value: &str| {
        if json_output {
            rows.push(json!({"key":key,"value":value}));
        } else {
            row(key, value);
        }
    };
    let mut warn = |message: String| {
        if json_output {
            warnings.push(message);
        } else {
            println!("! {message}");
        }
    };
    if !json_output {
        status(paths, s);
    }
    let plan = c.plan(paths, s)?;
    if let Some(name) = &s.profile {
        for id in &c.profile(name)?.tools {
            for issue in shell_issues(paths, adapters::get(id)?, &plan) {
                if json_output {
                    warn(issue);
                } else {
                    eprintln!("! {issue}");
                }
            }
        }
    }
    if let Some(reason) = plan.fallback_risk {
        warn(reason);
    }
    let shell = env::var("GUISE_SHELL").unwrap_or_else(|_| "not activated".into());
    row("shell", &shell);
    for k in c.bindings.keys() {
        let dir = paths.expand(Path::new(k))?;
        if !dir.is_dir() {
            warn(format!(
                "Missing bound directory: {} · remove with guise unbind",
                path(paths, &dir)
            ));
        }
    }
    if matches!(s.source.as_str(), "session" | "disabled")
        && let Err(e) = c.automatic(paths)
    {
        warn(format!("Automatic selection: {e}"));
    }
    let active = env::var("GUISE_ACTIVE_TARGET")
        .or_else(|_| env::var("GUISE_ACTIVE_PROFILE"))
        .ok();
    if active.as_deref().is_some_and(|n| c.profile(n).is_err()) {
        warn("Shell references a deleted profile · run guise auto".into());
    } else if active != s.profile {
        warn("Shell profile is out of date".into());
    }
    if paths.file.is_file() {
        row("config", &path(paths, &paths.file));
    } else {
        warn("Missing config · run `guise init`".into());
    }
    let mise = execution::mise(paths)?;
    row(
        "mise",
        &mise
            .as_ref()
            .map(|p| path(paths, p))
            .unwrap_or_else(|| "not found on PATH".into()),
    );
    let missing_required = c.settings.resolver == Mode::Mise && mise.is_none();
    row(
        "resolver",
        match c.settings.resolver {
            Mode::Path => "PATH",
            Mode::Auto if mise.is_none() => "PATH (fallback)",
            Mode::Auto => "mise → PATH",
            Mode::Mise => "mise (required)",
        },
    );
    if missing_required {
        warn(execution::missing_mise(paths));
    } else if c.settings.resolver == Mode::Auto && mise.is_none() && !json_output {
        println!("  Optional install: {}", execution::MISE_INSTALL);
    }
    if env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .next()
        .as_ref()
        != Some(&paths.shims)
    {
        warn("Guise shims are not first on PATH".into());
    }
    for bin in execution::bins(c) {
        if !paths.shims.join(bin).is_file() {
            warn(format!("Missing {bin} shim · run `guise reshim`"));
        }
        if missing_required {
            continue;
        }
        match execution::resolve(paths, c, bin) {
            Ok(p) => row(bin, &path(paths, &p)),
            Err(e) => warn(e.to_string()),
        }
    }
    if !json_output {
        println!("\n{}", style("2", "Profiles · authentication not checked"));
    }
    for (n, p) in &c.profiles {
        for id in &p.tools {
            let t = adapters::get(id)?;
            let ctx = t.context(paths, n, p)?;
            let note = if id == "git" {
                format!("{} · {}", t.diagnostic(&ctx), git_health(paths, &ctx))
            } else if ctx.dir.is_dir() {
                t.diagnostic(&ctx)
            } else {
                "missing directory · run `guise init`".into()
            };
            row(n, &format!("{id} · {note}"));
            if ctx.dir.is_dir() {
                use std::os::unix::fs::PermissionsExt;
                let mode = ctx.dir.metadata()?.permissions().mode() & 0o777;
                if mode & 0o077 != 0 {
                    warn(format!(
                        "{} has mode {mode:04o} · expected 0700",
                        path(paths, &ctx.dir)
                    ));
                }
                for spec in t.resources() {
                    if let Err(e) = adapters::check_share(&ctx, spec) {
                        warn(format!("{n} · {id} {}: {e}", spec.name));
                    }
                }
            }
        }
    }
    if json_output {
        println!(
            "{}",
            json!({"schema_version":1,"target":s.profile,"source":s.source,"authentication_checked":false,"checks":rows,"warnings":warnings})
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::shorten_path;
    use unicode_width::UnicodeWidthStr;

    #[test]
    fn statusline_keeps_the_end_of_long_paths() {
        let short = "~/Development/1L";
        assert_eq!(shorten_path(short), short);
        assert_eq!(
            shorten_path("~/Development/a-long-organization-name/platform/guise.toml"),
            "~/…/platform/guise.toml"
        );
        let exact = format!("/{}", "a".repeat(31));
        assert_eq!(shorten_path(&exact), exact);
        let wide = shorten_path(&format!("/{}", "界".repeat(40)));
        assert_eq!(wide.width(), 32);
        assert!(wide.ends_with('界'));
    }
}
