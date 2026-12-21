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
    if prior.first().is_some_and(|s| s == "create")
        && (prefix.starts_with("--tools=") || prior.last().is_some_and(|s| s == "--tools"))
    {
        let offset = prefix.rfind(['=', ',']).map_or(0, |i| i + 1);
        let head = &prefix[..offset];
        let selected = head.strip_prefix("--tools=").unwrap_or(head);
        if selected
            .split_terminator(',')
            .any(|id| adapters::get(id).is_err())
        {
            return;
        }
        for tool in TOOLS {
            if !selected.split(',').any(|id| id == tool.id()) {
                result.insert(format!("{}{}", &prefix[..offset], tool.id()));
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
                        .and_then(|id| adapters::get(id).ok())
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
                    .flat_map(|t| t.executables())
                    .map(|s| s.to_string()),
            ),
            "exec" if positional.len() == 1 => {
                result.insert("--".into());
            }
            "use" | "show" | "rename" | "add" | "remove" | "delete" | "bind" | "exec" | "login"
            | "share" | "unshare" => {
                if let Ok(config) = paths.load().and_then(|doc| Config::parse(&doc, paths)) {
                    profile_args(paths, &config, name, &positional, &mut result);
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

fn can_login(id: &str) -> bool {
    adapters::get(id).is_ok_and(|tool| tool.login_unavailable().is_none())
}

fn profile_args(
    paths: &Paths,
    c: &Config,
    cmd: &str,
    args: &[&String],
    out: &mut BTreeSet<String>,
) {
    let Some(name) = args.first() else {
        out.extend(c.profiles.keys().cloned());
        if cmd == "login"
            && let Ok(s) = c.resolve(paths, None)
            && let Some(n) = s.profile
        {
            out.extend(
                c.profiles[&n]
                    .tools
                    .iter()
                    .filter(|id| can_login(id))
                    .cloned(),
            );
        }
        return;
    };
    let Some(p) = c.profiles.get(*name) else {
        return;
    };
    match (cmd, args.len()) {
        ("add", 1) => out.extend(
            TOOLS
                .iter()
                .filter(|t| !p.tools.iter().any(|id| id == t.id()))
                .map(|t| t.id().into()),
        ),
        ("remove", 1) => out.extend(p.tools.iter().cloned()),
        ("login", 1) => out.extend(p.tools.iter().filter(|id| can_login(id)).cloned()),
        ("share" | "unshare", 1 | 2) => {
            for id in &p.tools {
                if args.get(1).is_some_and(|selected| *selected != id) {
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
                        out.insert(if args.len() == 1 {
                            id.clone()
                        } else {
                            resource.name.into()
                        });
                    }
                }
            }
        }
        _ => {}
    }
}
