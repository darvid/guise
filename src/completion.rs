use crate::{
    Cli,
    adapters::{self, TOOLS},
    config::{Config, Paths},
    shell::Shell,
};
use clap::{CommandFactory, ValueEnum};
use std::collections::BTreeSet;

// Shells pass only Guise arguments, ending with the (possibly empty) current word.
// Output is data, never shell code: only CLI names, validated profiles and tool IDs.
pub fn complete(paths: &Paths, words: &[String]) {
    let Some((prefix, prior)) = words.split_last() else {
        return;
    };
    let mut cli = Cli::command();
    cli.build();
    let mut result = BTreeSet::new();
    if (prior.first().is_some_and(|s| s == "create")
        || prior.starts_with(&["environment".into(), "create".into()]))
        && (prefix.starts_with("--tools=") || prior.last().is_some_and(|s| s == "--tools"))
    {
        let offset = prefix.rfind(['=', ',']).map_or(0, |i| i + 1);
        let head = &prefix[..offset];
        let selected = head.strip_prefix("--tools=").unwrap_or(head);
        let Ok(ids) = selected
            .split_terminator(',')
            .map(adapters::cli_id)
            .collect::<anyhow::Result<BTreeSet<_>>>()
        else {
            return;
        };
        for &tool in TOOLS {
            if !ids.contains(tool.id()) {
                result.extend(adapters::tool_names(tool).map(|name| format!("{head}{name}")));
            }
        }
    } else if let Some((name, args)) = prior.split_first() {
        let Some(command) = cli.find_subcommand(name).filter(|s| !s.is_hide_set()) else {
            return;
        };
        if args.iter().any(|s| s == "--") {
            return;
        }
        if args.last().is_some_and(|s| s == "--description") {
            return;
        }
        for arg in command.get_arguments().filter(|arg| !arg.is_hide_set()) {
            if let Some(long) = arg.get_long() {
                if long == "adc"
                    && args
                        .last()
                        .and_then(|id| adapters::cli_tool(id).ok())
                        .and_then(|t| t.adc_login())
                        .is_none()
                {
                    continue;
                }
                let flag = format!("--{long}");
                if !args.contains(&flag)
                    && (prefix.starts_with('-')
                        || long != "help" && command.get_positionals().count() == 0)
                {
                    result.insert(flag);
                }
            }
        }
        let positional: Vec<_> = args.iter().filter(|s| !s.starts_with('-')).collect();
        match name.as_str() {
            "activate" | "completions" if positional.is_empty() => {
                result.extend(
                    Shell::value_variants()
                        .iter()
                        .filter_map(|s| s.to_possible_value())
                        .map(|v| v.get_name().into()),
                );
            }
            "which" if positional.is_empty() => result.extend(
                TOOLS
                    .iter()
                    .flat_map(|t| adapters::tool_names(*t))
                    .map(|s| s.to_string()),
            ),
            "exec" if positional.len() == 1 => {
                result.insert("--".into());
            }
            "environment" if positional.is_empty() => result.extend(
                command
                    .get_subcommands()
                    .filter(|s| !s.is_hide_set())
                    .map(|s| s.get_name().into()),
            ),
            "verify" | "status" | "environment" | "diff" | "set" | "unset" | "isolate"
            | "inherit" | "use" | "show" | "rename" | "add" | "remove" | "delete" | "bind"
            | "exec" | "login" | "share" | "unshare" => {
                if let Ok(config) = paths.load().and_then(|doc| Config::parse(&doc, paths)) {
                    profile_args(paths, &config, name, &positional, prefix, &mut result);
                }
            }
            _ => {}
        }
    } else {
        result.extend(
            cli.get_subcommands()
                .filter(|c| !c.is_hide_set())
                .map(|c| c.get_name().to_owned()),
        );
        if prefix.starts_with('-') {
            result.extend(["--help".to_owned(), "--version".to_owned()]);
        }
    }
    for item in result.into_iter().filter(|item| item.starts_with(prefix)) {
        println!("{item}");
    }
}

fn names(id: &str) -> impl Iterator<Item = String> {
    adapters::get(id)
        .into_iter()
        .flat_map(adapters::tool_names)
        .map(String::from)
}

fn can_login(id: &str) -> bool {
    adapters::get(id).is_ok_and(|tool| tool.login_unavailable().is_none())
}

fn profile_args(
    paths: &Paths,
    c: &Config,
    cmd: &str,
    args: &[&String],
    prefix: &str,
    out: &mut BTreeSet<String>,
) {
    if cmd == "environment" {
        if args.len() == 1 {
            for n in c.profiles.keys() {
                match args[0].as_str() {
                    "create" if !n.contains(':') => {
                        out.insert(format!("{n}:"));
                    }
                    "list" if !n.contains(':') => {
                        out.insert(n.clone());
                    }
                    "rename" | "delete" if n.contains(':') => {
                        out.insert(n.clone());
                    }
                    _ => {}
                }
            }
        } else if args.first().is_some_and(|a| a.as_str() == "create") {
            out.extend([
                "--explicit-only".into(),
                "--description".into(),
                "--tools".into(),
            ]);
        } else if args.first().is_some_and(|a| a.as_str() == "delete") {
            out.insert("--purge".into());
        }
        return;
    }
    if args.is_empty() || (cmd == "diff" && args.len() == 1) {
        out.extend(
            c.profiles
                .iter()
                .filter(|(_, p)| cmd != "bind" || !p.explicit_only)
                .map(|(n, _)| n.clone()),
        );
        if !matches!(cmd, "rename" | "delete")
            && let Ok(s) = c.resolve(paths, None)
            && let Some(n) = s.profile
        {
            let parent = crate::config::parts(&n).0;
            for key in c.profiles[parent].environments.keys() {
                if cmd != "bind" || !c.profiles[parent].environments[key].explicit_only {
                    out.insert(format!(":{key}"));
                }
            }
        }
        if cmd == "login"
            && let Ok(s) = c.resolve(paths, None)
            && let Some(n) = s.profile
        {
            out.extend(
                c.profile(&n)
                    .unwrap()
                    .tools
                    .iter()
                    .filter(|id| can_login(id))
                    .flat_map(|id| names(id)),
            );
        }
        return;
    };
    let Ok(name) = c.qualify(paths, args[0]) else {
        return;
    };
    let Ok(p) = c.profile(&name) else {
        return;
    };
    match (cmd, args.len()) {
        ("set" | "unset", 1) => {
            out.insert("description".into());
            if p.parent_storage.is_some() {
                out.extend(["explicit_only".into(), "color".into()]);
            } else {
                out.insert("default_environment".into());
            }
            for id in &p.tools {
                if let Ok(t) = adapters::get(id) {
                    out.extend(
                        t.settings()
                            .iter()
                            .filter(|k| !p.inherited(id) || t.runtime_setting(k))
                            .flat_map(|k| {
                                adapters::tool_names(t).map(move |name| format!("{name}.{k}"))
                            }),
                    );
                }
            }
        }
        ("set", 2) if args[1] == "default_environment" => {
            out.extend(p.environments.keys().cloned())
        }
        ("set", 2) if args[1] == "explicit_only" => out.extend(["true".into(), "false".into()]),
        ("isolate" | "inherit", _) => {
            let head = &prefix[..prefix.rfind(',').map_or(0, |i| i + 1)];
            let Ok(selected) = args[1..]
                .iter()
                .map(|s| s.as_str())
                .chain([head])
                .flat_map(|s| s.split_terminator(','))
                .map(adapters::cli_id)
                .collect::<anyhow::Result<BTreeSet<_>>>()
            else {
                return;
            };
            out.extend(
                p.tools
                    .iter()
                    .filter(|id| {
                        p.inherited(id) == (cmd == "isolate") && !selected.contains(id.as_str())
                    })
                    .flat_map(|id| names(id))
                    .map(|name| format!("{head}{name}")),
            );
        }
        ("add", 1) => out.extend(
            TOOLS
                .iter()
                .filter(|t| !p.tools.iter().any(|id| id == t.id()))
                .flat_map(|t| adapters::tool_names(*t))
                .map(String::from),
        ),
        ("verify" | "remove", 1) => out.extend(p.tools.iter().flat_map(|id| names(id))),
        ("login", 1) => out.extend(
            p.tools
                .iter()
                .filter(|id| can_login(id))
                .flat_map(|id| names(id)),
        ),
        ("share" | "unshare", 1 | 2) => {
            for id in &p.tools {
                if p.inherited(id)
                    || args.get(1).is_some_and(|selected| {
                        adapters::cli_id(selected).ok() != Some(id.as_str())
                    })
                {
                    continue;
                }
                let Ok(tool) = adapters::get(id) else {
                    continue;
                };
                for resource in tool.resources() {
                    let key = format!("share_{}", resource.name);
                    let enabled = p
                        .options
                        .get(id)
                        .and_then(|o| o.get(&key))
                        .and_then(toml::Value::as_bool)
                        .unwrap_or(false);
                    if enabled == (cmd == "unshare") {
                        if args.len() == 1 {
                            out.extend(names(id));
                        } else {
                            out.insert(resource.name.into());
                        }
                    }
                }
            }
        }
        _ => {}
    }
}
