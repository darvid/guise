use crate::{Config, Paths, adapters, config, editable_profile};
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use std::collections::BTreeSet;
use toml_edit::{Array, DocumentMut, Item, value};

#[derive(Subcommand)]
pub enum Action {
    /// Add an environment to a profile, e.g. work:staging
    Create {
        target: String,
        /// Extra tools with independent storage
        #[arg(long, value_delimiter = ',')]
        tools: Vec<String>,
        #[arg(long)]
        description: Option<String>,
        #[arg(long)]
        explicit_only: bool,
    },
    /// List environments, optionally for one profile
    List { profile: Option<String> },
    /// Rename an environment without moving tool state
    Rename { target: String, new: String },
    /// Remove an environment; --purge only considers isolated tools
    Delete {
        target: String,
        #[arg(long)]
        purge: bool,
    },
}

pub fn split(target: &str) -> Result<(&str, &str)> {
    let (profile, key) = target
        .split_once(':')
        .context("expected profile:environment")?;
    config::name(profile)?;
    config::name(key)?;
    Ok((profile, key))
}

pub fn create(
    doc: &mut DocumentMut,
    c: &Config,
    target: &str,
    tools: &[String],
    description: Option<String>,
    explicit_only: bool,
) -> Result<()> {
    let (profile, _) = split(target)?;
    c.profile(profile)?;
    ensure!(
        !c.profiles.contains_key(target),
        "environment already exists"
    );
    let item = editable_profile(doc, target);
    if !tools.is_empty() {
        item["tools"] = value(tools.iter().collect::<Array>());
    }
    if let Some(desc) = description {
        item["description"] = value(desc);
    }
    if explicit_only {
        item["explicit_only"] = value(true);
    }
    Ok(())
}

pub fn list(c: &Config, profile: Option<&str>) -> Result<()> {
    if let Some(n) = profile {
        config::name(n)?;
        c.profile(n)?;
    }
    for (n, p) in &c.profiles {
        let (parent, Some(key)) = config::parts(n) else {
            continue;
        };
        if profile.is_none_or(|filter| filter == parent) {
            let label = if p.explicit_only {
                "  explicit only"
            } else if c.profile(parent)?.default_environment.as_deref() == Some(key) {
                "  default"
            } else {
                ""
            };
            println!("{n}{label}");
        }
    }
    Ok(())
}

pub fn toggle(
    doc: &mut DocumentMut,
    c: &Config,
    target: &str,
    id: &str,
    enable: bool,
) -> Result<()> {
    let (profile, key) = split(target)?;
    let parent = c.profile(profile)?;
    let env = &parent.environments[key];
    let item = editable_profile(doc, target);
    let mut local = env.tools.clone();
    let mut disabled = env.disabled.clone();
    if enable {
        disabled.retain(|v| v != id);
        if !parent.tools.iter().any(|v| v == id) {
            local.push(id.into());
        }
    } else {
        local.retain(|v| v != id);
        disabled.push(id.into());
        if env.tools.iter().any(|v| v == id) {
            item[id]["isolated"] = value(true);
        }
    }
    item["tools"] = value(local.iter().collect::<Array>());
    item["disabled"] = value(disabled.iter().collect::<Array>());
    Ok(())
}

pub fn storage(
    doc: &mut DocumentMut,
    c: &Config,
    target: &str,
    tools: &[String],
    isolated: bool,
) -> Result<()> {
    let (profile, key) = split(target)?;
    let parent = c.profile(profile)?;
    let selected = c.profile(target)?;
    let item = editable_profile(doc, target);
    let mut local = parent.environments[key].tools.clone();
    for id in tools {
        ensure!(
            selected.tools.contains(id),
            adapters::disabled(adapters::get(id)?, target)
        );
        if !isolated {
            ensure!(
                parent.tools.contains(id),
                "{id} is not enabled on {profile}"
            );
            local.retain(|v| v != id);
        }
        if isolated {
            item[id]["isolated"] = value(true);
        } else if let Some(table) = item.get_mut(id).and_then(Item::as_table_like_mut) {
            table.remove("isolated");
            // Unsharing writes false. Those inactive flags must not block
            // returning to a parent with its own sharing policy.
            let inactive: Vec<_> = table
                .iter()
                .filter(|(key, value)| key.starts_with("share_") && value.as_bool() == Some(false))
                .map(|(key, _)| key.to_owned())
                .collect();
            for key in inactive {
                table.remove(&key);
            }
        }
    }
    if local != parent.environments[key].tools {
        item["tools"] = value(local.iter().collect::<Array>());
    }
    Ok(())
}

pub fn setting(
    doc: &mut DocumentMut,
    c: &Config,
    target: &str,
    key: &str,
    raw: Option<&str>,
) -> Result<()> {
    let p = c.profile(target)?;
    let item = editable_profile(doc, target);
    let (table, field) = if let Some((id, field)) = key.split_once('.') {
        if id != "env" {
            let adapter = adapters::get(id)?;
            ensure!(
                p.tools.iter().any(|tool| tool == id),
                adapters::disabled(adapter, target)
            );
            ensure!(
                adapter.settings().contains(&field),
                "unknown setting: {key}"
            );
        } else {
            ensure!(
                adapters::allowed(field),
                "reserved or invalid environment key"
            );
        }
        (&mut item[id], field)
    } else {
        ensure!(
            matches!(key, "description")
                || (p.parent_storage.is_none() && key == "default_environment")
                || (p.parent_storage.is_some() && matches!(key, "explicit_only" | "color")),
            "expected tool.setting or environment setting"
        );
        (item, key)
    };
    if let Some(raw) = raw {
        table[field] = if matches!(key, "explicit_only" | "git.inherit_global") {
            value(raw.parse::<bool>().context("expected true or false")?)
        } else {
            value(raw)
        };
    } else {
        table
            .as_table_like_mut()
            .and_then(|t| t.remove(field))
            .context("setting not present on this target")?;
    }
    Ok(())
}

pub fn rename_or_delete(
    doc: &mut DocumentMut,
    c: &Config,
    target: &str,
    new: Option<&str>,
) -> Result<()> {
    let (parent, key) = split(target)?;
    let profile = c.profile(parent)?;
    let env = profile
        .environments
        .get(key)
        .context("unknown environment")?;
    editable_profile(doc, target);
    let item = editable_profile(doc, parent);
    let mut old = item["environments"]
        .as_table_mut()
        .context("invalid environments")?
        .remove(key)
        .context("unknown environment")?;
    if let Some(new) = new {
        config::name(new)?;
        ensure!(
            !profile.environments.contains_key(new),
            "environment already exists"
        );
        let storage = env.storage_id.as_deref().unwrap_or(key);
        if new == storage {
            old.as_table_mut().unwrap().remove("storage_id");
        } else {
            old["storage_id"] = value(storage);
        }
        item["environments"][new] = old;
    }
    if profile.default_environment.as_deref() == Some(key) {
        if let Some(new) = new {
            item["default_environment"] = value(new);
        } else {
            item.as_table_mut().unwrap().remove("default_environment");
        }
    }
    references(
        doc,
        c,
        target,
        new.map(|n| format!("{parent}:{n}")).as_deref(),
    );
    Ok(())
}

pub fn references(doc: &mut DocumentMut, c: &Config, old: &str, new: Option<&str>) {
    let update = |item: &mut Item, key: &str, target: &str| {
        if let Some(suffix) = target
            .strip_prefix(old)
            .filter(|s| s.is_empty() || s.starts_with(':'))
        {
            if let Some(n) = new {
                item[key] = value(format!("{n}{suffix}"));
            } else if let Some(table) = item.as_table_like_mut() {
                table.remove(key);
            }
        }
    };
    if let Some(target) = &c.default {
        update(doc.as_item_mut(), "default", target);
    }
    for (key, target) in &c.bindings {
        update(&mut doc["bindings"], key, target);
    }
}

pub fn diff(
    paths: &Paths,
    c: &Config,
    first: &str,
    second: Option<&str>,
    json_output: bool,
) -> Result<()> {
    let (left, right) = if let Some(right) = second {
        (c.qualify(paths, first)?, right)
    } else {
        (
            c.resolve(paths, None)?
                .profile
                .context("no active profile")?,
            first,
        )
    };
    let right = c.qualify(paths, right)?;
    let a = c.profile(&left)?;
    let b = c.profile(&right)?;
    let mut changes = Vec::new();
    if !json_output {
        println!("{left} → {right}");
    }
    let mut change = |key: &str, a: &str, b: &str| {
        if a != b {
            if key
                .split_once('.')
                .is_some_and(|(_, field)| crate::output::private_setting(field))
            {
                if json_output {
                    changes.push(serde_json::json!({"key":key,"redacted":true}));
                } else {
                    println!("  {key}  changed (redacted)");
                }
                return;
            }
            if json_output {
                changes.push(serde_json::json!({"key":key,"from":a,"to":b}));
            } else {
                println!("  {key:<25} {a} → {b}");
            }
        }
    };
    for id in a.tools.iter().chain(&b.tools).collect::<BTreeSet<_>>() {
        let storage = |p: &config::Profile, n: &str| {
            if p.tools.contains(id) {
                format!("{} ({})", p.scope(id), p.tool_storage(n, id))
            } else {
                "disabled".into()
            }
        };
        change(
            &format!("{id}.storage"),
            &storage(a, &left),
            &storage(b, &right),
        );
        let opts = |p: &config::Profile| {
            if p.tools.contains(id) {
                p.options.get(id).cloned().unwrap_or_default()
            } else {
                toml::Table::new()
            }
        };
        let (x, y) = (opts(a), opts(b));
        for key in x.keys().chain(y.keys()).collect::<BTreeSet<_>>() {
            let render = |v: Option<&toml::Value>| match v {
                Some(toml::Value::String(s)) => s.clone(),
                Some(v) => v.to_string(),
                None => "—".into(),
            };
            change(
                &format!("{id}.{key}"),
                &render(x.get(key)),
                &render(y.get(key)),
            );
        }
    }
    for key in a.env.keys().chain(b.env.keys()).collect::<BTreeSet<_>>() {
        if a.env.get(key) != b.env.get(key) {
            if json_output {
                changes.push(serde_json::json!({"key":format!("env.{key}"),"redacted":true}));
            } else {
                println!("  env.{key}  changed (redacted)");
            }
        }
    }
    if json_output {
        println!(
            "{}",
            serde_json::json!({"schema_version":1,"from":left,"to":right,"changes":changes})
        );
    }
    Ok(())
}
