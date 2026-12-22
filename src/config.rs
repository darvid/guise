use crate::adapters::{self, Plan, TOOLS};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env,
    fs::{self, File},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
use toml_edit::DocumentMut;

pub struct Paths {
    pub home: PathBuf,
    pub config: PathBuf,
    pub file: PathBuf,
    pub trust: PathBuf,
    pub shims: PathBuf,
}
impl Paths {
    pub fn new() -> Result<Self> {
        let home = PathBuf::from(env::var_os("HOME").context("HOME is required")?);
        ensure!(home.is_absolute(), "HOME must be absolute");
        let root = |key: &str, fallback: &str| {
            env::var_os(key)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(fallback))
        };
        let config = root("XDG_CONFIG_HOME", ".config");
        Ok(Self {
            file: config.join("guise/config.toml"),
            trust: root("XDG_STATE_HOME", ".local/state").join("guise/trust.toml"),
            shims: root("XDG_DATA_HOME", ".local/share").join("guise/shims"),
            config,
            home,
        })
    }
    pub fn expand(&self, p: &Path) -> Result<PathBuf> {
        let p = match p.strip_prefix("~") {
            Ok(rest) => self.home.join(rest),
            Err(_) => p.to_owned(),
        };
        ensure!(p.is_absolute(), "expected an absolute or ~/ path");
        Ok(p)
    }
    pub fn lock(&self) -> Result<File> {
        let dir = self.file.parent().unwrap();
        private_dir(dir)?;
        let file = File::options()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(dir.join("config.lock"))?;
        file.lock()?;
        Ok(file)
    }
    pub fn load(&self) -> Result<DocumentMut> {
        let raw = match fs::read_to_string(&self.file) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => "schema_version = 1\n".into(),
            Err(e) => return Err(e.into()),
        };
        raw.parse()
            .map_err(|_| anyhow::anyhow!("invalid TOML in {}", self.file.display()))
    }
}
pub fn private_dir(p: &Path) -> Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(p)?;
    ensure!(
        !p.is_symlink() && p.is_dir(),
        "unsafe directory: {}",
        p.display()
    );
    Ok(())
}
pub fn save(path: &Path, data: &str) -> Result<()> {
    let dir = path.parent().unwrap();
    private_dir(dir)?;
    ensure!(!path.is_symlink(), "refusing to replace symbolic link");
    let mut f = tempfile::NamedTempFile::new_in(dir)?;
    f.write_all(data.as_bytes())?;
    f.as_file().sync_all()?;
    f.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::name;
    #[test]
    fn profile_name_boundaries() {
        for valid in ["0", "work-1l", "team_2", &"a".repeat(64)] {
            assert!(name(valid).is_ok());
        }
        for invalid in [
            "",
            "-team",
            "_team",
            "../work",
            "Work",
            "a/b",
            "a.b",
            &"a".repeat(65),
        ] {
            assert!(name(invalid).is_err());
        }
    }
}
pub fn name(s: &str) -> Result<()> {
    ensure!(
        (1..=64).contains(&s.len())
            && s.bytes().enumerate().all(|(i, b)| b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || (i > 0 && b"_-".contains(&b))),
        "invalid profile name"
    );
    Ok(())
}
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub resolver: Mode,
    pub unconfigured: Policy,
    pub statusline: bool,
}
#[derive(Deserialize, Default, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Auto,
    Mise,
    Path,
}
#[derive(Deserialize, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Policy {
    #[default]
    Deny,
    Passthrough,
}
mod environments;
pub use environments::parts;

#[derive(Deserialize, Default)]
pub struct Profile {
    #[serde(default)]
    pub environments: BTreeMap<String, environments::Environment>,
    pub default_environment: Option<String>,
    #[serde(skip)]
    pub parent_storage: Option<String>,
    #[serde(skip)]
    pub isolated: std::collections::BTreeSet<String>,
    #[serde(skip)]
    pub explicit_only: bool,
    #[serde(skip)]
    pub color: Option<String>,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    pub description: Option<String>,
    /// Original namespace for tool state, independent of the displayed name.
    pub storage_id: Option<String>,
    #[serde(flatten)]
    pub options: BTreeMap<String, toml::Table>,
}
impl Profile {
    pub fn storage<'a>(&'a self, name: &'a str) -> &'a str {
        self.storage_id.as_deref().unwrap_or(name)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    schema_version: u32,
    pub default: Option<String>,
    #[serde(default)]
    pub profiles: BTreeMap<String, Profile>,
    #[serde(default)]
    pub bindings: BTreeMap<String, String>,
    #[serde(default)]
    pub settings: Settings,
}
impl Config {
    pub fn parse(doc: &DocumentMut, paths: &Paths) -> Result<Self> {
        let mut c: Self = toml::from_str(&doc.to_string()).map_err(|_| {
            anyhow::anyhow!("invalid configuration schema; check settings and profile fields")
        })?;
        ensure!(c.schema_version == 1, "unsupported schema version");
        let mut dirs = vec![];
        let mut owners = BTreeMap::new();
        for (n, p) in &c.profiles {
            name(n)?;
            let storage = p.storage(n);
            name(storage)?;
            ensure!(
                owners.insert(storage, n).is_none()
                    && (storage == n || !c.profiles.contains_key(storage)),
                "profile name {storage} is reserved for existing tool storage"
            );
        }
        c.expand_environments()?;
        for (n, p) in &c.profiles {
            for key in p.options.keys() {
                adapters::get(key)?;
            }
            for (i, id) in p.tools.iter().enumerate() {
                ensure!(!p.tools[..i].contains(id), "duplicate tool: {id}");
                adapters::get(id)?;
            }
            for (k, v) in &p.env {
                ensure!(
                    adapters::allowed(k) && !v.contains('\0'),
                    "reserved or invalid environment key: {k}"
                );
            }
            for tool in TOOLS {
                if p.tools.iter().any(|id| id == tool.id()) || p.options.contains_key(tool.id()) {
                    let ctx = tool.context(paths, n, p)?;
                    if p.inherited(tool.id()) {
                        continue;
                    }
                    let dir = ctx.dir.canonicalize().unwrap_or(ctx.dir);
                    ensure!(
                        !dirs.iter().any(
                            |other: &PathBuf| dir.starts_with(other) || other.starts_with(&dir)
                        ),
                        "overlapping tool directories"
                    );
                    dirs.push(dir);
                }
            }
        }
        let mut seen = std::collections::HashSet::new();
        for (path, n) in &c.bindings {
            c.automatic_target(n)?;
            let path = paths.expand(Path::new(path))?;
            ensure!(
                seen.insert(path.canonicalize().unwrap_or(path)),
                "duplicate directory binding"
            );
        }
        if let Some(n) = &c.default {
            c.automatic_target(n)?;
        }
        Ok(c)
    }
    pub fn profile(&self, n: &str) -> Result<&Profile> {
        self.profiles
            .get(
                n.strip_suffix(':')
                    .filter(|s| !s.contains(':'))
                    .unwrap_or(n),
            )
            .with_context(|| format!("unknown profile: {n}"))
    }
    pub fn resolve(&self, paths: &Paths, explicit: Option<&str>) -> Result<Selection> {
        if let Some(n) = explicit {
            let full = self.qualify(paths, n)?;
            return self.select(&full, "explicit");
        }
        if env::var_os("GUISE_SESSION_DISABLED").is_some() {
            return Ok(Selection::none("disabled"));
        }
        if let Some(n) = env::var_os("GUISE_SESSION_OVERRIDE") {
            return self
                .select(n.to_str().context("invalid session override")?, "session")
                .context("invalid shell override · run guise auto or guise off");
        }
        self.automatic(paths)
    }
    pub fn automatic(&self, paths: &Paths) -> Result<Selection> {
        let selected = |n: &str, source: &str| -> Result<Selection> {
            self.automatic_target(n)?;
            self.select(n, source)
        };
        let cwd = env::current_dir()?.canonicalize()?;
        if let Some((file, hash, n)) = project(&cwd)? {
            ensure!(
                trust_map(paths)?.get(&file) == Some(&hash),
                "{} requires trust; review it and run guise trust",
                file
            );
            return selected(&n, &format!("project: {file}"));
        }
        if let Some((path, n)) = self.matching_bindings(paths, &cwd)?.first() {
            return selected(n, &format!("binding: {path}"));
        }
        match &self.default {
            Some(n) => selected(n, "default"),
            None => Ok(Selection::none("none")),
        }
    }
    pub fn matching_bindings(&self, paths: &Paths, cwd: &Path) -> Result<Vec<(&str, &str)>> {
        let mut matches = Vec::new();
        for (key, name) in &self.bindings {
            let dir = paths.expand(Path::new(key))?;
            let dir = dir.canonicalize().unwrap_or(dir);
            if cwd.starts_with(&dir) {
                matches.push((dir.components().count(), key.as_str(), name.as_str()));
            }
        }
        matches.sort_unstable_by(|a, b| b.cmp(a));
        Ok(matches
            .into_iter()
            .map(|(_, key, name)| (key, name))
            .collect())
    }
    pub fn plan(&self, paths: &Paths, s: &Selection) -> Result<Plan> {
        Plan::build(
            paths,
            s.profile
                .as_deref()
                .map(|n| self.profile(n).map(|p| (n, p)))
                .transpose()?,
        )
    }
}
#[derive(serde::Serialize)]
pub struct Selection {
    pub profile: Option<String>,
    pub source: String,
}
impl Selection {
    pub fn none(source: &str) -> Self {
        Self {
            profile: None,
            source: source.into(),
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    profile: String,
}
fn project(cwd: &Path) -> Result<Option<(String, String, String)>> {
    for dir in cwd.ancestors() {
        let file = dir.join("guise.toml");
        if file.is_symlink() {
            bail!("project file may not be a symlink")
        }
        if file.try_exists()? {
            ensure!(file.is_file(), "invalid project file");
            let raw = fs::read_to_string(&file)?;
            let p: Project = toml::from_str(&raw)
                .map_err(|_| anyhow::anyhow!("invalid guise.toml; only profile is allowed"))?;
            return Ok(Some((
                file.to_str().context("non-UTF8 project path")?.into(),
                format!("{:x}", Sha256::digest(raw)),
                p.profile,
            )));
        }
    }
    Ok(None)
}
fn trust_map(paths: &Paths) -> Result<BTreeMap<String, String>> {
    if !paths.trust.try_exists()? {
        return Ok(BTreeMap::new());
    }
    toml::from_str(&fs::read_to_string(&paths.trust)?)
        .map_err(|_| anyhow::anyhow!("invalid trust store"))
}
pub fn trust(paths: &Paths, c: &Config, enable: bool) -> Result<()> {
    let (file, hash, n) =
        project(&env::current_dir()?.canonicalize()?)?.context("no guise.toml found")?;
    let mut map = trust_map(paths)?;
    if enable {
        c.automatic_target(&n)?;
        map.insert(file.clone(), hash);
    } else {
        map.remove(&file);
    }
    save(&paths.trust, &toml::to_string(&map)?)?;
    let action = if enable { "Trusted" } else { "Untrusted" };
    crate::output::success(&format!(
        "{action} {}",
        crate::output::path(paths, Path::new(&file))
    ));
    Ok(())
}
