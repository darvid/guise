mod adapters;
mod completion;
mod config;
mod environment;
mod execution;
mod opencode;
mod output;
mod shell;
mod verify;
use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand};
use config::{Config, Paths, Selection};
use serde_json::json;
use shell::Shell;
use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};
use toml_edit::{Array, DocumentMut, value};

#[derive(Parser)]
#[command(
    version,
    about = "Switch developer identities",
    disable_help_subcommand = true,
    override_help = "Switch developer identities\n\nUsage: guise <command>\n\n  use <profile>     Switch this shell\n  switch            Pick a profile\n  auto              Follow the current directory\n  off               Restore the original environment\n  status            Show the active identity\n  exec <name> -- …  Run once as a profile\n\n  Setup       init, activate, completions, login, opencode\n  Profiles    create, list, show, rename, add, remove, delete, share, unshare\n  Targets     environment, set, unset, isolate, inherit, diff\n  Projects    bind, unbind, bindings, trust, untrust\n  Inspect     current, verify, explain, env, doctor, which, shims, reshim\n\nRun guise <command> --help for details."
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}
#[derive(clap::Args)]
struct Sharing {
    profile: String,
    tool: String,
    /// Resource listed by `guise share`
    resource: String,
}
#[derive(Subcommand)]
enum Cmd {
    /// Create configuration, provision tools and install Guise shims
    Init,
    /// Resolve the current directory's Claude Agent settings for OpenCode
    Opencode {
        /// Install or refresh the OpenCode v2 server plugin
        #[arg(long, conflicts_with = "uninstall")]
        install: bool,
        /// Remove only the Guise-managed plugin
        #[arg(long)]
        uninstall: bool,
    },
    /// List sharing settings or enable sharing, e.g. guise share work claude instructions
    Share {
        #[arg(requires_all = ["tool", "resource"])]
        profile: Option<String>,
        tool: Option<String>,
        /// Resource listed by `guise share`
        resource: Option<String>,
    },
    /// Remove Guise-managed sharing for one resource
    Unshare(Sharing),
    Activate {
        shell: Shell,
    },
    /// Print standalone Tab completion definitions
    Completions {
        shell: Shell,
    },
    #[command(name = "__complete", hide = true)]
    Complete {
        #[arg(last = true)]
        words: Vec<String>,
    },
    Create {
        name: String,
        /// Comma-separated tool IDs or executable names, e.g. claude,gh,vc
        #[arg(long, value_delimiter = ',')]
        tools: Vec<String>,
        #[arg(long)]
        description: Option<String>,
    },
    /// Manage profile environments, e.g. work:staging
    Environment {
        #[command(subcommand)]
        action: environment::Action,
    },
    /// Set tool.key, env.KEY, description or selection policy
    Set {
        target: String,
        key: String,
        #[arg(required_unless_present = "prompt")]
        value: Option<String>,
        /// Enter a tool account privately in the terminal instead of argv.
        #[arg(long, conflicts_with = "value")]
        prompt: bool,
    },
    /// Remove a local setting
    Unset {
        target: String,
        key: String,
    },
    /// Use independent storage for environment tools
    Isolate {
        target: String,
        #[arg(required = true, value_delimiter = ',')]
        tools: Vec<String>,
    },
    /// Use parent storage, keeping local runtime overrides
    Inherit {
        target: String,
        #[arg(required = true, value_delimiter = ',')]
        tools: Vec<String>,
    },
    /// Compare two targets or compare the active target with one other
    Diff {
        first: String,
        second: Option<String>,
        #[arg(long)]
        json: bool,
    },
    List {
        #[arg(long)]
        json: bool,
    },
    Show {
        name: String,
        #[arg(long)]
        json: bool,
    },
    Add {
        name: String,
        tool: String,
    },
    Remove {
        name: String,
        tool: String,
    },
    /// Rename a profile and its bindings without moving tool data
    Rename {
        old: String,
        new: String,
    },
    Delete {
        name: String,
        #[arg(long)]
        purge: bool,
    },
    Use {
        name: String,
    },
    Switch,
    Auto,
    Off,
    Current {
        #[arg(long)]
        json: bool,
    },
    Bind {
        name: String,
        path: Option<PathBuf>,
    },
    Unbind {
        path: Option<PathBuf>,
    },
    Bindings,
    /// Run a command with the selected identity
    Exec {
        name: String,
        #[arg(last = true, required = true)]
        command: Vec<OsString>,
    },
    Login {
        profile_or_tool: String,
        tool: Option<String>,
        /// Log in to Google Application Default Credentials separately
        #[arg(long)]
        adc: bool,
    },
    /// Compare observed logins with expected accounts. Only a match exits zero.
    Verify(verify::Args),
    Status {
        /// Inspect a target without changing this shell
        target: Option<String>,
        /// Allow remote identity checks for supported tools
        #[arg(long)]
        verify: bool,
        /// Include observed accounts and projects in local diagnostics.
        #[arg(long)]
        show_identity: bool,
        #[arg(long)]
        json: bool,
    },
    Explain,
    Env,
    Doctor {
        #[arg(long)]
        json: bool,
    },
    Which {
        tool: String,
    },
    Reshim,
    Shims,
    Trust,
    Untrust,
    #[command(name = "__hook", hide = true)]
    Hook {
        shell: Shell,
        action: String,
        arg: Option<String>,
    },
}
fn provision(paths: &Paths, c: &Config, n: &str) -> Result<Vec<String>> {
    let mut changes = Vec::new();
    let p = c.profile(n)?;
    for id in &p.tools {
        // Only gcloud has per-configuration setup within a shared root.
        let t = adapters::get(id)?;
        if p.inherited(id) && !t.setup_inherited() {
            continue;
        }
        let ctx = t.context(paths, n, p)?;
        changes.extend(t.provision(&ctx)?);
    }
    Ok(changes)
}
fn report(changes: Vec<String>) {
    if changes.is_empty() {
        output::success("Already up to date");
    }
    for change in changes {
        output::success(&change);
    }
}
fn sharing(
    paths: &Paths,
    c: &Config,
    mut doc: DocumentMut,
    args: &Sharing,
    enable: bool,
) -> Result<()> {
    let Sharing {
        profile,
        tool,
        resource,
    } = args;
    let p = c.profile(profile)?;
    let adapter = adapters::get(tool)?;
    ensure!(p.tools.contains(tool), adapters::disabled(adapter, profile));
    ensure!(
        !p.inherited(tool),
        "manage inherited sharing on the parent profile"
    );
    let flag = format!("share_{resource}");
    ensure!(
        adapter.resources().iter().any(|r| r.name == resource),
        "{tool} cannot share {resource}"
    );
    let previous = p
        .options
        .get(tool)
        .and_then(|o| o.get(&flag))
        .and_then(toml::Value::as_bool)
        .unwrap_or(false);
    if previous != enable {
        ensure!(
            !paths.file.is_symlink(),
            "refusing to replace symbolic link"
        );
        editable_profile(&mut doc, profile)[tool][&flag] = value(enable);
    }
    let updated = Config::parse(&doc, paths)?;
    let ctx = adapter.context(paths, profile, updated.profile(profile)?)?;
    if enable {
        adapter.prepare_share(&ctx, resource)?;
    }
    let mut changes = adapter.provision(&ctx)?;
    if previous != enable {
        config::save(&paths.file, &doc.to_string())?;
        if changes.is_empty() {
            let action = if enable { "Enabled" } else { "Disabled" };
            changes.push(format!("{action} {resource} sharing → {profile}"));
        }
    }
    report(changes);
    Ok(())
}
// Older Guise versions wrote inline tables. Make the edited profile
// extensible with [profiles.<name>.<tool>] without rewriting other profiles.
fn editable_profile<'a>(doc: &'a mut DocumentMut, name: &str) -> &'a mut toml_edit::Item {
    fn expand(item: &mut toml_edit::Item, implicit: bool) {
        if !item.is_table() {
            let mut table = item
                .as_inline_table()
                .cloned()
                .unwrap_or_default()
                .into_table();
            table.set_implicit(implicit);
            *item = toml_edit::Item::Table(table);
        }
    }
    expand(&mut doc["profiles"], true);
    let (parent, env) = config::parts(name);
    let profile = &mut doc["profiles"][parent];
    expand(profile, false);
    if let Some(key) = env {
        expand(&mut profile["environments"], true);
        let target = &mut profile["environments"][key];
        expand(target, false);
        return target;
    }
    profile
}
fn binding_path(paths: &Paths, input: Option<PathBuf>, allow_missing: bool) -> Result<PathBuf> {
    let p = input.unwrap_or_else(|| ".".into());
    let p = if p.starts_with("~") {
        paths.expand(&p)?
    } else {
        p
    };
    if allow_missing && !p.try_exists()? {
        let mut missing = Vec::new();
        let mut parent = p.as_path();
        while !parent.try_exists()? {
            missing.push(parent.file_name().context("invalid missing directory")?);
            parent = parent.parent().context("missing parent")?;
            if parent.as_os_str().is_empty() {
                parent = Path::new(".");
            }
        }
        let mut resolved = parent.canonicalize()?;
        resolved.extend(missing.into_iter().rev());
        return Ok(resolved);
    }
    ensure!(p.is_dir(), "not a directory: {}", p.display());
    Ok(p.canonicalize()?)
}
fn mutate(paths: &Paths, c: &Config, mut doc: DocumentMut, cmd: Cmd) -> Result<()> {
    let mut prepare = None;
    let mut purge = vec![];
    let message = match cmd {
        Cmd::Environment {
            action:
                environment::Action::Create {
                    target,
                    tools,
                    description,
                    explicit_only,
                },
        } => {
            environment::create(&mut doc, c, &target, &tools, description, explicit_only)?;
            prepare = Some(target.clone());
            format!("Created {target}")
        }
        Cmd::Set {
            ref target,
            ref key,
            ..
        }
        | Cmd::Unset {
            ref target,
            ref key,
        } => {
            let raw = match cmd {
                Cmd::Set { prompt: true, .. } => {
                    use std::io::{self, IsTerminal};
                    let tool = key
                        .strip_suffix(".account")
                        .context("--prompt requires TOOL.account")?;
                    ensure!(
                        adapters::get(tool)?.settings().contains(&"account"),
                        "this tool cannot report an account"
                    );
                    ensure!(
                        io::stdin().is_terminal() && io::stderr().is_terminal(),
                        "--prompt requires a terminal"
                    );
                    Some(
                        dialoguer::Password::new()
                            .with_prompt(format!("Expected {tool} account for {target}"))
                            .interact()?,
                    )
                }
                Cmd::Set { value, .. } => Some(value.context("expected a setting value")?),
                _ => None,
            };
            environment::setting(&mut doc, c, target, key, raw.as_deref())?;
            if matches!(key.as_str(), "gcloud.configuration" | "claude.config_dir") {
                prepare = Some(target.clone());
            }
            format!("Updated {target} · {key}")
        }
        Cmd::Isolate {
            ref target,
            ref tools,
        }
        | Cmd::Inherit {
            ref target,
            ref tools,
        } => {
            environment::storage(
                &mut doc,
                c,
                target,
                tools,
                matches!(cmd, Cmd::Isolate { .. }),
            )?;
            prepare = Some(target.clone());
            format!("Updated {target} · {}", tools.join(", "))
        }
        Cmd::Init => {
            let fallback = match c.settings.resolver {
                config::Mode::Path => false,
                config::Mode::Auto => execution::mise(paths)?.is_none(),
                config::Mode::Mise => {
                    execution::mise(paths)?.with_context(|| execution::missing_mise(paths))?;
                    false
                }
            };
            let mut changes = Vec::new();
            if !paths.file.try_exists()? {
                config::save(&paths.file, &doc.to_string())?;
                changes.push("Created config".into());
            }
            for n in c.profiles.keys() {
                changes.extend(provision(paths, c, n)?);
            }
            if execution::reshim(paths, c)? {
                changes.push("Shims updated".into());
            }
            report(changes);
            if fallback {
                eprintln!(
                    "  mise not found · using PATH\n  Install mise for tool version management: {}",
                    execution::MISE_INSTALL
                );
            }
            return Ok(());
        }
        Cmd::Share {
            profile: Some(profile),
            tool: Some(tool),
            resource: Some(resource),
        } => {
            return sharing(
                paths,
                c,
                doc,
                &Sharing {
                    profile,
                    tool,
                    resource,
                },
                true,
            );
        }
        Cmd::Unshare(args) => return sharing(paths, c, doc, &args, false),
        Cmd::Create {
            name,
            tools,
            description,
        } => {
            config::name(&name)?;
            ensure!(!c.profiles.contains_key(&name), "profile already exists");
            editable_profile(&mut doc, &name)["tools"] = value(tools.iter().collect::<Array>());
            if let Some(desc) = description {
                doc["profiles"][&name]["description"] = value(desc);
            }
            prepare = Some(name.clone());
            format!("Created {name}")
        }
        Cmd::Add { ref name, ref tool } | Cmd::Remove { ref name, ref tool } => {
            let mut tools = c.profile(name)?.tools.clone();
            if matches!(cmd, Cmd::Add { .. }) {
                ensure!(!tools.contains(tool), "already enabled");
                tools.push(tool.clone());
                prepare = Some(name.clone());
            } else {
                ensure!(tools.contains(tool), "not enabled");
                tools.retain(|x| x != tool);
            }
            if name.contains(':') {
                environment::toggle(&mut doc, c, name, tool, matches!(cmd, Cmd::Add { .. }))?;
            } else {
                editable_profile(&mut doc, name)["tools"] = value(tools.iter().collect::<Array>());
            }
            if matches!(cmd, Cmd::Add { .. }) {
                format!("Added {tool} to {name}")
            } else {
                format!("Removed {tool} from {name}")
            }
        }
        Cmd::Rename { old, new } => {
            let profile = c.profile(&old)?;
            if old.contains(':') {
                environment::rename_or_delete(&mut doc, c, &old, Some(&new))?;
            } else {
                config::name(&new)?;
                ensure!(
                    !c.profiles.contains_key(&new),
                    "profile already exists: {new}"
                );
                let storage = profile.storage(&old);
                editable_profile(&mut doc, &old);
                let profiles = doc["profiles"].as_table_mut().context("invalid profiles")?;
                let mut item = profiles.remove(&old).context("missing profile")?;
                if storage == new {
                    item.as_table_mut()
                        .context("invalid profile")?
                        .remove("storage_id");
                } else {
                    item["storage_id"] = value(storage);
                }
                profiles.insert(&new, item);
                environment::references(&mut doc, c, &old, Some(&new));
            }
            format!("Renamed {old} → {new}")
        }
        Cmd::Delete {
            name,
            purge: requested,
        } => {
            let p = c.profile(&name)?;
            ensure!(
                p.environments.is_empty(),
                "delete environments before deleting their profile"
            );
            if requested {
                for id in &p.tools {
                    if p.inherited(id) {
                        continue;
                    }
                    let t = adapters::get(id)?;
                    let dir = t.context(paths, &name, p)?.dir;
                    ensure!(
                        dir == t.directory(paths, p.storage(&name)) && !dir.is_symlink(),
                        "refusing to purge custom or linked directory"
                    );
                    if dir.try_exists()? {
                        ensure!(
                            dir.is_dir() && dir.canonicalize()? == dir,
                            "unsafe purge path"
                        );
                        purge.push(dir);
                    }
                }
                if !purge.is_empty() {
                    let prompt = format!(
                        "Permanently delete {}?",
                        purge
                            .iter()
                            .map(|p| p.display().to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                    ensure!(
                        dialoguer::Confirm::new()
                            .with_prompt(prompt)
                            .default(false)
                            .interact()?,
                        "cancelled"
                    );
                }
            }
            if name.contains(':') {
                environment::rename_or_delete(&mut doc, c, &name, None)?;
            } else {
                doc["profiles"]
                    .as_table_like_mut()
                    .context("invalid profiles")?
                    .remove(&name);
                environment::references(&mut doc, c, &name, None);
            }
            format!("Deleted {name}")
        }
        Cmd::Bind { ref path, .. } | Cmd::Unbind { ref path } => {
            let dir = binding_path(paths, path.clone(), matches!(cmd, Cmd::Unbind { .. }))?;
            let mut removed = false;
            for k in c.bindings.keys() {
                let stored = paths.expand(Path::new(k))?;
                if stored == dir || stored.canonicalize().ok().as_ref() == Some(&dir) {
                    doc["bindings"].as_table_like_mut().unwrap().remove(k);
                    removed = true;
                }
            }
            if let Cmd::Bind { name, .. } = cmd {
                c.profile(&name)?;
                doc["bindings"][dir.to_str().context("invalid path")?] = value(&name);
                format!("{} → {name}", output::path(paths, &dir))
            } else {
                ensure!(removed, "no binding here");
                format!("Unbound {}", output::path(paths, &dir))
            }
        }
        Cmd::Trust | Cmd::Untrust => return config::trust(paths, c, matches!(cmd, Cmd::Trust)),
        Cmd::Reshim => {
            output::success(if execution::reshim(paths, c)? {
                "Shims updated"
            } else {
                "Already up to date"
            });
            return Ok(());
        }
        _ => unreachable!(),
    };
    let updated = Config::parse(&doc, paths)?;
    if let Some(n) = &prepare {
        provision(paths, &updated, n)?;
    }
    if adapters::TOOLS
        .iter()
        .any(|t| t.managed(c) != t.managed(&updated))
    {
        execution::reshim(paths, &updated)?;
    }
    config::save(&paths.file, &doc.to_string())?;
    for dir in purge {
        fs::remove_dir_all(&dir)
            .with_context(|| format!("profile deleted, purge failed for {}", dir.display()))?;
    }
    output::success(&message);
    Ok(())
}
fn details(
    paths: &Paths,
    c: &Config,
    s: &Selection,
    n: &str,
    json_output: bool,
    verify: bool,
    show_identity: bool,
) -> Result<serde_json::Value> {
    let p = c.profile(n)?;
    let plan = c.plan(paths, s)?;
    let probes = verify::Probes {
        paths,
        config: c,
        plan: &plan,
    };
    let mut tools = serde_json::Map::new();
    for id in &p.tools {
        let t = adapters::get(id)?;
        let ctx = t.context(paths, n, p)?;
        let exists = ctx.dir.is_dir();
        let auth = probes.observe(t, &ctx, verify);
        let check = verify.then(|| {
            let mut result = probes.evaluate(t, &ctx, auth.as_ref(), None);
            if !show_identity {
                result.redact();
            }
            result
        });
        let (authenticated, email) = match auth.as_ref() {
            Some(adapters::AuthStatus::SignedIn { email }) => {
                (Some(true), email.as_deref().filter(|_| show_identity))
            }
            Some(adapters::AuthStatus::Verified(_)) => (Some(true), None),
            Some(adapters::AuthStatus::SignedOut) => (Some(false), None),
            Some(adapters::AuthStatus::Configured) | None => (None, None),
        };
        let adc = t.adc_present(&ctx);
        if !json_output {
            if matches!(auth, Some(adapters::AuthStatus::Configured)) {
                output::configured_row(id, &t.diagnostic(&ctx));
            } else if show_identity && let Some(adapters::AuthStatus::Verified(account)) = &auth {
                output::auth_row(id, authenticated, Some(account), adc);
            } else {
                output::auth_row(id, authenticated, email, adc);
            }
            if p.parent_storage.is_some() {
                output::tool_scope(p, id);
            }
            if s.source != "explicit" {
                output::shell_warnings(paths, t, &plan);
            }
            if let Some(result) = &check
                && result.verification == verify::State::Mismatch
            {
                let field = if result.reason == Some("project_mismatch") {
                    "project"
                } else {
                    "account"
                };
                println!("! {id} {field} mismatch");
            }
            continue;
        }
        let mut info = json!({"storage":p.scope(id),"directory":ctx.dir,"exists":exists,"diagnostic":t.diagnostic(&ctx),"authenticated":authenticated});
        if p.parent_storage.is_some() {
            info["settings"] = json!(output::settings(p, id));
        }
        if matches!(auth, Some(adapters::AuthStatus::Configured)) {
            info["configured"] = json!(true);
        }
        if show_identity && let Some(adapters::AuthStatus::Verified(account)) = &auth {
            info["account"] = json!(account);
        }
        if let Some(email) = email {
            info["email"] = json!(email);
        }
        if let Some(result) = check {
            if result.reason == Some("account_mismatch") {
                info["account_mismatch"] = json!(true);
            }
            info["verification"] = json!(result.verification);
            info["check"] = json!(result);
        }
        if let Some(present) = adc {
            info["adc_present"] = json!(present);
        }
        tools.insert(id.clone(), info);
    }
    Ok(
        json!({"name":n,"description":p.description,"tools":tools,"environment_keys":p.env.keys().collect::<Vec<_>>()}),
    )
}
fn inspect(paths: &Paths, c: &Config, s: Selection, cmd: Cmd) -> Result<()> {
    let n = s.profile.as_deref();
    let active = n.unwrap_or("none");
    let resolver = format!("{:?}", c.settings.resolver).to_lowercase();
    match cmd {
        Cmd::Current { json: true } => println!("{}", json!(s)),
        Cmd::Current { json: false } => println!("{active}"),
        Cmd::Status {
            json,
            verify,
            show_identity,
            ..
        } => {
            if !json {
                output::status(paths, &s);
            }
            let details = n
                .map(|name| details(paths, c, &s, name, json, verify, show_identity))
                .transpose()?;
            if json {
                println!(
                    "{}",
                    json!({
                        "schema_version":1, "target":n, "profile":n,
                        "source":s.source, "resolver":resolver, "details":details
                    })
                );
            }
        }
        Cmd::Env => {
            let plan = c.plan(paths, &s)?;
            for k in plan.set.keys() {
                println!("{k}=<redacted>");
            }
            for k in &plan.unset {
                println!("unset {k}");
            }
        }
        Cmd::Explain => output::explain(paths, c, &s)?,
        Cmd::Doctor { json } => output::doctor(paths, c, &s, json)?,
        _ => unreachable!(),
    }
    Ok(())
}
fn main() -> Result<()> {
    let paths = Paths::new()?;
    let argv: Vec<_> = env::args_os().collect();
    if let Some(bin) = Path::new(&argv[0]).file_name().and_then(|x| x.to_str())
        && adapters::by_bin(bin).is_some()
    {
        let c = Config::parse(&paths.load()?, &paths)?;
        let mut args = argv.clone();
        args[0] = bin.into();
        return execution::run(&paths, &c, &c.resolve(&paths, None)?, &args, false, true);
    }
    let cmd = Cli::parse().cmd;
    let machine = matches!(
        &cmd,
        Cmd::Verify(verify::Args { json: true, .. })
            | Cmd::Status { json: true, .. }
            | Cmd::Show { json: true, .. }
            | Cmd::Diff { json: true, .. }
            | Cmd::Doctor { json: true }
    );
    match dispatch(paths, cmd) {
        Err(_) if machine => {
            // Don't include parse errors, paths or native output in an agent response.
            println!(
                "{}",
                json!({"schema_version":1,"ok":false,"error":{"code":"invalid_request"}})
            );
            std::process::exit(1);
        }
        result => result,
    }
}
impl Cmd {
    fn normalize_tools(&mut self) -> Result<()> {
        match self {
            Cmd::Create { tools, .. }
            | Cmd::Environment {
                action: environment::Action::Create { tools, .. },
            }
            | Cmd::Isolate { tools, .. }
            | Cmd::Inherit { tools, .. } => {
                let mut seen = std::collections::BTreeSet::new();
                let mut ids = Vec::new();
                for name in tools.iter() {
                    let id = adapters::cli_id(name)?;
                    if seen.insert(id) {
                        ids.push(id.to_owned());
                    }
                }
                *tools = ids;
            }
            Cmd::Add { tool, .. }
            | Cmd::Remove { tool, .. }
            | Cmd::Share {
                tool: Some(tool), ..
            }
            | Cmd::Unshare(Sharing { tool, .. })
            | Cmd::Verify(verify::Args {
                tool: Some(tool), ..
            }) => {
                *tool = adapters::cli_id(tool)?.into();
            }
            Cmd::Login {
                profile_or_tool,
                tool,
                ..
            } => {
                let name = tool.as_mut().unwrap_or(profile_or_tool);
                *name = adapters::cli_id(name)?.into();
            }
            Cmd::Set { key, .. } | Cmd::Unset { key, .. } => {
                if let Some((name, field)) = key.split_once('.')
                    && name != "env"
                {
                    *key = format!("{}.{field}", adapters::cli_id(name)?);
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn dispatch(paths: Paths, mut cmd: Cmd) -> Result<()> {
    cmd.normalize_tools()?;
    match cmd {
        Cmd::Opencode { install, uninstall } if install || uninstall => {
            return opencode::install(&paths, uninstall);
        }
        Cmd::Activate { shell } => return shell.activate(&paths),
        Cmd::Completions { shell } => return shell.completions(),
        Cmd::Complete { words } => {
            completion::complete(&paths, &words);
            return Ok(());
        }
        _ => {}
    }
    let write = matches!(
        cmd,
        Cmd::Init
            | Cmd::Environment {
                action: environment::Action::Create { .. }
                    | environment::Action::Delete { .. }
                    | environment::Action::Rename { .. }
            }
            | Cmd::Set { .. }
            | Cmd::Unset { .. }
            | Cmd::Isolate { .. }
            | Cmd::Inherit { .. }
            | Cmd::Share {
                profile: Some(_),
                ..
            }
            | Cmd::Unshare(_)
            | Cmd::Create { .. }
            | Cmd::Rename { .. }
            | Cmd::Delete { .. }
            | Cmd::Add { .. }
            | Cmd::Remove { .. }
            | Cmd::Bind { .. }
            | Cmd::Unbind { .. }
            | Cmd::Reshim
            | Cmd::Trust
            | Cmd::Untrust
    );
    let _lock = write.then(|| paths.lock()).transpose()?;
    let doc = paths.load()?;
    let c = Config::parse(&doc, &paths)?;
    let mut cmd = match cmd {
        Cmd::Environment {
            action: environment::Action::Delete { target, purge },
        } => {
            let name = c.qualify(&paths, &target)?;
            environment::split(&name)?;
            Cmd::Delete { name, purge }
        }
        Cmd::Environment {
            action: environment::Action::Rename { target, new },
        } => {
            let old = c.qualify(&paths, &target)?;
            environment::split(&old)?;
            Cmd::Rename { old, new }
        }
        other => other,
    };
    match &mut cmd {
        Cmd::Environment {
            action: environment::Action::Create { target, .. },
        }
        | Cmd::Set { target, .. }
        | Cmd::Unset { target, .. }
        | Cmd::Isolate { target, .. }
        | Cmd::Inherit { target, .. }
        | Cmd::Show { name: target, .. }
        | Cmd::Add { name: target, .. }
        | Cmd::Remove { name: target, .. }
        | Cmd::Share {
            profile: Some(target),
            ..
        }
        | Cmd::Unshare(Sharing {
            profile: target, ..
        })
        | Cmd::Bind { name: target, .. } => {
            *target = c.qualify(&paths, target)?;
            if target.ends_with(':')
                && !matches!(
                    cmd,
                    Cmd::Bind { .. } | Cmd::Show { .. } | Cmd::Set { .. } | Cmd::Unset { .. }
                )
            {
                bail!("use the parent profile name to edit it");
            }
        }
        _ => {}
    }
    if write {
        return mutate(&paths, &c, doc, cmd);
    }
    match cmd {
        Cmd::Environment {
            action: environment::Action::List { profile },
        } => environment::list(&c, profile.as_deref())?,
        Cmd::Verify(args) => {
            let code = verify::run(&paths, &c, &args)?;
            if code != 0 {
                std::process::exit(code);
            }
        }
        Cmd::Diff {
            first,
            second,
            json,
        } => environment::diff(&paths, &c, &first, second.as_deref(), json)?,
        Cmd::Opencode { .. } => opencode::resolve(&paths, &c)?,
        Cmd::Hook { shell, action, arg } => shell.hook(&paths, &c, &action, arg.as_deref())?,
        Cmd::Use { .. } | Cmd::Switch | Cmd::Auto | Cmd::Off => {
            bail!("activate Guise in your shell first: guise activate <shell>")
        }
        Cmd::List { json: true } => println!("{}", json!(c.profiles.keys().collect::<Vec<_>>())),
        Cmd::Share { profile: None, .. } => output::sharing(&c, &paths)?,
        Cmd::List { json: false } => output::list(&c, &paths),
        Cmd::Show { name, json } => output::show(&paths, &c, &name, json)?,
        Cmd::Bindings => {
            for (k, n) in c.bindings {
                println!("{} → {n}", output::path(&paths, Path::new(&k)));
            }
        }
        Cmd::Which { tool } => {
            let bin = if adapters::by_bin(&tool).is_some() {
                tool.as_str()
            } else {
                adapters::cli_tool(&tool)?.executables()[0]
            };
            println!("{}", execution::resolve(&paths, &c, bin)?.display());
        }
        Cmd::Shims => {
            for bin in execution::bins(&c) {
                let path = paths.shims.join(bin);
                let target = path
                    .read_link()
                    .map(|p| output::path(&paths, &p))
                    .unwrap_or_else(|_| "missing".into());
                println!("{bin:8} → {target}");
            }
        }
        Cmd::Exec { name, command } => execution::run(
            &paths,
            &c,
            &c.resolve(&paths, Some(&name))?,
            &command,
            true,
            false,
        )?,
        Cmd::Login {
            profile_or_tool,
            tool,
            adc,
        } => {
            let (n, id) = match tool {
                Some(t) => (Some(profile_or_tool), t),
                None => (None, profile_or_tool),
            };
            let s = c.resolve(&paths, n.as_deref())?;
            let n = s.profile.as_deref().context("no active profile")?;
            let t = adapters::get(&id)?;
            let p = c.profile(n)?;
            ensure!(p.tools.contains(&id), adapters::disabled(t, n));
            let ctx = t.context(&paths, n, p)?;
            let login = if adc {
                t.adc_login()
                    .context("--adc requires gcloud")?
                    .iter()
                    .map(OsString::from)
                    .collect()
            } else {
                t.login_args(&ctx)?
            };
            t.provision(&ctx)?;
            let mut args = vec![OsString::from(t.executables()[0])];
            args.extend(login);
            execution::run(&paths, &c, &s, &args, true, false)?;
        }
        _ => {
            let target = if let Cmd::Status { target, .. } = &cmd {
                target.as_deref()
            } else {
                None
            };
            inspect(&paths, &c, c.resolve(&paths, target)?, cmd)?;
        }
    }
    Ok(())
}
