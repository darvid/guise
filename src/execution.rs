use crate::{
    adapters::{self, TOOLS},
    config::{Config, Mode, Paths, Policy, Selection, private_dir},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    os::unix::{
        fs::{MetadataExt, PermissionsExt, symlink},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};

pub fn bins(c: &Config) -> impl Iterator<Item = &'static str> {
    TOOLS
        .iter()
        .filter(move |t| t.managed(c))
        .flat_map(|t| t.executables().iter().copied())
}
pub fn reshim(paths: &Paths, c: &Config) -> Result<bool> {
    let mut changed = false;
    private_dir(&paths.shims)?;
    let exe = env::current_exe()?.canonicalize()?;
    for t in TOOLS.iter().filter(|t| !t.managed(c)) {
        for bin in t.executables() {
            let link = paths.shims.join(bin);
            if link.read_link().is_ok_and(|target| target == exe) {
                fs::remove_file(link)?;
                changed = true;
            }
        }
    }
    for bin in bins(c) {
        let dest = paths.shims.join(bin);
        if dest.is_symlink() {
            let target = dest.read_link()?;
            if target == exe {
                continue;
            }
            ensure!(
                target.file_name() == exe.file_name(),
                "refusing to replace unrelated link: {}",
                dest.display()
            );
            let tmp = tempfile::tempdir_in(&paths.shims)?;
            let link = tmp.path().join(bin);
            symlink(&exe, &link)?;
            fs::rename(link, dest)?;
        } else {
            symlink(&exe, &dest).with_context(|| format!("cannot create {}", dest.display()))?;
        }
        changed = true;
    }
    Ok(changed)
}
fn search(paths: &Paths) -> Result<Vec<PathBuf>> {
    let skip = paths.shims.canonicalize().unwrap_or(paths.shims.clone());
    Ok(
        env::split_paths(&env::var_os("PATH").context("PATH not set")?)
            .filter(|p| {
                !p.as_os_str().is_empty() && p.canonicalize().as_ref().unwrap_or(p) != &skip
            })
            .collect(),
    )
}
fn usable(p: &Path) -> bool {
    p.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}
fn find(dirs: &[PathBuf], bin: &str) -> Option<PathBuf> {
    dirs.iter().map(|p| p.join(bin)).find(|p| usable(p))
}
pub fn shell_uses_shim(paths: &Paths, bin: &str) -> bool {
    let dirs: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect();
    let Some(first) = find(&dirs, bin) else {
        return false;
    };
    first.parent().is_some_and(|dir| dir == paths.shims)
        && first
            .canonicalize()
            .is_ok_and(|target| env::current_exe().is_ok_and(|exe| exe == target))
}
pub const MISE_INSTALL: &str = "https://mise.jdx.dev/getting-started.html";

pub fn missing_mise(paths: &Paths) -> String {
    format!(
        "mise is required but was not found on PATH.\n  Install: {MISE_INSTALL}\n  Or set resolver = \"auto\" under [settings] in {}",
        paths.file.display()
    )
}

pub fn mise(paths: &Paths) -> Result<Option<PathBuf>> {
    Ok(find(&search(paths)?, "mise"))
}
pub fn resolve(paths: &Paths, c: &Config, bin: &str) -> Result<PathBuf> {
    ensure!(adapters::by_bin(bin).is_some(), "unknown executable: {bin}");
    let dirs = search(paths)?;
    let mut found = None;
    let mise = match c.settings.resolver {
        Mode::Path => None,
        Mode::Auto => find(&dirs, "mise"),
        Mode::Mise => Some(find(&dirs, "mise").with_context(|| missing_mise(paths))?),
    };
    if let Some(mise) = mise {
        let out = Command::new(mise)
            .env("PATH", env::join_paths(&dirs)?)
            .env("MISE_OFFLINE", "1")
            .env("MISE_AUTO_INSTALL", "0")
            .env("MISE_UPGRADE_AUTO_PRUNE", "0")
            .env("MISE_LOCKFILE_AUTO_PRUNE", "0")
            .args(["which", bin])
            .output()?;
        if out.status.success() {
            let p = PathBuf::from(std::str::from_utf8(&out.stdout)?.trim_end());
            ensure!(
                p.is_absolute() && usable(&p),
                "mise returned an invalid {bin} executable"
            );
            found = Some(p);
        }
    }
    if c.settings.resolver == Mode::Mise && found.is_none() {
        bail!("mise could not resolve {bin}")
    }
    let p = found
        .or_else(|| find(&dirs, bin))
        .with_context(|| format!("{bin} not found; install it or check PATH"))?;
    let m = p.metadata()?;
    let me = env::current_exe()?.metadata()?;
    ensure!(
        (m.dev(), m.ino()) != (me.dev(), me.ino()),
        "recursive shim for {bin}"
    );
    Ok(p)
}

// Status probes never prompt or forward native output (which can contain PII).
pub fn probe(cmd: &mut Command) -> Option<Output> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return child.wait_with_output().ok(),
            Ok(None) if start.elapsed() < Duration::from_secs(5) => {
                std::thread::sleep(Duration::from_millis(10))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

pub fn run(
    paths: &Paths,
    c: &Config,
    s: &Selection,
    argv: &[OsString],
    explicit: bool,
    shim: bool,
) -> Result<()> {
    let program = argv.first().context("expected a command")?;
    let plan = c.plan(paths, s)?;
    let adapter = program.to_str().and_then(adapters::by_bin);
    if let Some(reason) = &plan.fallback_risk
        && !adapter.is_some_and(|t| t.can_bootstrap_adc(&argv[1..]))
    {
        bail!("{reason}");
    }
    let mut cmd;
    if let Some(bin) = program.to_str()
        && let Some(t) = adapter
    {
        let profile = s
            .profile
            .as_deref()
            .map(|name| c.profile(name).map(|p| (name, p)))
            .transpose()?;
        let enabled = profile.filter(|(_, p)| p.tools.iter().any(|id| id == t.id()));
        if let Some((name, _)) = profile {
            ensure!(
                enabled.is_some() || c.settings.unconfigured == Policy::Passthrough,
                "{bin} is not enabled for {name}"
            );
        }
        let depth = env::var("GUISE_SHIM_DEPTH")
            .unwrap_or_default()
            .parse::<u8>()
            .unwrap_or_default();
        ensure!(depth < 8, "shim recursion limit reached");
        cmd = Command::new(resolve(paths, c, bin)?);
        cmd.env("GUISE_SHIM_DEPTH", (depth + 1).to_string());
        plan.apply(&mut cmd, s.profile.as_deref());
        if let Some((name, p)) = enabled {
            t.dispatch(&t.context(paths, name, p)?, &mut cmd, &argv[1..])?;
        }
    } else {
        ensure!(!shim, "invalid shim");
        cmd = Command::new(program);
        plan.apply(&mut cmd, s.profile.as_deref());
    }
    if explicit {
        if paths.shims.is_dir() {
            let mut dirs = search(paths)?;
            dirs.insert(0, paths.shims.clone());
            cmd.env("PATH", env::join_paths(dirs)?);
        }
        cmd.env_remove("GUISE_SESSION_DISABLED").env(
            "GUISE_SESSION_OVERRIDE",
            s.profile.as_deref().context("missing profile")?,
        );
    }
    let err = cmd.args(&argv[1..]).exec();
    Err(err).with_context(|| format!("cannot execute {}", OsStr::new(program).to_string_lossy()))
}
