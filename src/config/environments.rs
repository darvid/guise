use super::{Config, Paths, Profile, Selection, name};
use crate::adapters;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Environment {
    pub description: Option<String>,
    pub storage_id: Option<String>,
    pub explicit_only: bool,
    pub color: Option<String>,
    pub tools: Vec<String>,
    pub disabled: Vec<String>,
    pub env: BTreeMap<String, String>,
    #[serde(flatten)]
    pub options: BTreeMap<String, toml::Table>,
}

pub fn parts(target: &str) -> (&str, Option<&str>) {
    match target.split_once(':') {
        Some((profile, environment)) => (profile, (!environment.is_empty()).then_some(environment)),
        None => (target, None),
    }
}

impl Profile {
    pub fn inherited(&self, id: &str) -> bool {
        self.parent_storage.is_some() && !self.isolated.contains(id)
    }
    pub fn scope(&self, id: &str) -> &'static str {
        if self.parent_storage.is_none() {
            "profile"
        } else if self.inherited(id) {
            "inherited"
        } else {
            "isolated"
        }
    }
    pub fn tool_storage<'a>(&'a self, target: &'a str, id: &str) -> &'a str {
        if let Some(storage) = &self.parent_storage
            && !self.isolated.contains(id)
        {
            storage
        } else {
            self.storage(parts(target).0)
        }
    }

    fn overlay(&self, profile: &str, storage: &str, env: &Environment) -> Result<Self> {
        let parent = self.storage(profile);
        let mut p = Self {
            description: env.description.clone(),
            parent_storage: Some(parent.into()),
            storage_id: Some(format!("{parent}.{storage}")),
            explicit_only: env.explicit_only,
            color: env.color.clone(),
            env: self.env.clone(),
            tools: self.tools.clone(),
            ..Self::default()
        };
        ensure!(
            matches!(
                env.color.as_deref(),
                None | Some("red" | "yellow" | "green" | "blue" | "cyan" | "magenta")
            ),
            "invalid environment color"
        );
        p.env.extend(env.env.clone());
        let mut declared = BTreeSet::new();
        for id in env.tools.iter().chain(&env.disabled) {
            adapters::get(id)?;
            ensure!(declared.insert(id), "duplicate environment tool: {id}");
        }
        for id in &env.tools {
            if !p.tools.contains(id) {
                p.tools.push(id.clone());
            }
        }
        p.tools.retain(|id| !env.disabled.contains(id));
        for (id, options) in &env.options {
            adapters::get(id)?;
            if options.get("isolated").and_then(toml::Value::as_bool) == Some(true)
                && !p.tools.contains(id)
                && !env.disabled.contains(id)
            {
                p.tools.push(id.clone());
            }
            ensure!(
                p.tools.contains(id) || env.disabled.contains(id) || options.is_empty(),
                "{id} is not enabled; add it to the profile or environment first"
            );
        }
        for id in p.tools.iter().chain(&env.disabled) {
            let mut settings = env.options.get(id).cloned().unwrap_or_default();
            let isolated = settings
                .remove("isolated")
                .map(|v| v.as_bool().context("isolated must be true or false"))
                .transpose()?;
            ensure!(
                !(env.tools.contains(id) && isolated == Some(false)),
                "{id} cannot both declare local storage and inherit it"
            );
            let adapter = adapters::get(id)?;
            // A tool declared locally never silently starts using parent credentials.
            if isolated == Some(true) || env.tools.contains(id) || !self.tools.contains(id) {
                ensure!(
                    !settings.contains_key("config_dir"),
                    "environment storage cannot be redirected"
                );
                p.isolated.insert(id.clone());
            } else {
                for key in settings.keys() {
                    ensure!(
                        adapter.runtime_setting(key),
                        "{id}.{key} requires isolated storage"
                    );
                }
                let mut inherited = self.options.get(id).cloned().unwrap_or_default();
                inherited.extend(settings);
                settings = inherited;
            }
            if !settings.is_empty() {
                p.options.insert(id.clone(), settings);
            }
        }
        Ok(p)
    }
}

impl Config {
    // Materialize one effective profile per target so all dispatch paths use
    // the same options. The original TOML remains the only writable model.
    pub(super) fn expand_environments(&mut self) -> Result<()> {
        let mut targets = BTreeMap::new();
        for (profile, parent) in &self.profiles {
            let mut reserved = BTreeSet::new();
            for (key, env) in &parent.environments {
                name(key)?;
                let storage = env.storage_id.as_ref().unwrap_or(key);
                name(storage)?;
                ensure!(
                    reserved.insert(storage)
                        && (storage == key || !parent.environments.contains_key(storage)),
                    "reserved environment name: {storage}"
                );
                let target = format!("{profile}:{key}");
                let effective = parent
                    .overlay(profile, storage, env)
                    .with_context(|| format!("invalid environment: {target}"))?;
                targets.insert(target, effective);
            }
            if let Some(default) = &parent.default_environment {
                let env = parent
                    .environments
                    .get(default)
                    .context("unknown default environment")?;
                ensure!(
                    !env.explicit_only,
                    "explicit-only environment cannot be the default"
                );
            }
        }
        self.profiles.extend(targets);
        Ok(())
    }
    pub fn qualify(&self, paths: &Paths, n: &str) -> Result<String> {
        if n.starts_with(':') {
            let current = self
                .resolve(paths, None)?
                .profile
                .context("select a profile before using :environment")?;
            Ok(format!("{}{n}", parts(&current).0))
        } else {
            Ok(n.into())
        }
    }
    pub(super) fn select(&self, n: &str, source: &str) -> Result<Selection> {
        let p = self.profile(n)?;
        let target = if !n.contains(':')
            && let Some(default) = &p.default_environment
        {
            format!("{n}:{default}")
        } else {
            n.into()
        };
        Ok(Selection {
            profile: Some(target),
            source: source.into(),
        })
    }
    pub fn automatic_target(&self, n: &str) -> Result<()> {
        ensure!(
            !self.profile(n)?.explicit_only,
            "{n} is explicit-only; use guise use or guise exec"
        );
        Ok(())
    }
}
