use crate::{
    adapters::managed,
    config::{Config, Paths, Selection},
};
use anyhow::{Context, Result, bail, ensure};
use clap::ValueEnum;
use std::{env, fmt::Write, io::IsTerminal};
#[derive(Clone, Copy, ValueEnum, PartialEq)]
pub enum Shell {
    Bash,
    Zsh,
    Fish,
}
fn statusline_enabled(default: bool) -> bool {
    match env::var("GUISE_STATUSLINE")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "1" | "on" | "yes" | "true" => true,
        "0" | "off" | "no" | "false" => false,
        _ => default,
    }
}
impl Shell {
    fn quote(self, s: &str) -> String {
        let value = if self == Self::Fish {
            s.replace('\\', "\\\\").replace('\'', "\\'")
        } else {
            s.replace('\'', "'\\''")
        };
        format!("'{value}'")
    }
    fn assign(self, out: &mut String, k: &str, v: Option<&str>) {
        let line = match (self, v) {
            (Self::Fish, Some(v)) => format!("set -gx {k} {}", self.quote(v)),
            (Self::Fish, None) => format!("set -eg {k}"),
            (_, Some(v)) => format!("export {k}={}", self.quote(v)),
            (_, None) => format!("unset {k}"),
        };
        out.push_str(&line);
        out.push('\n');
    }
    fn binary(self) -> Result<String> {
        let exe = env::current_exe()?.canonicalize()?;
        Ok(self.quote(exe.to_str().context("invalid executable path")?))
    }
    pub fn completions(self) -> Result<()> {
        let script = match self {
            Self::Bash => include_str!("completion.bash"),
            Self::Fish => include_str!("completion.fish"),
            Self::Zsh => include_str!("completion.zsh"),
        };
        println!("{}", script.replace("@GUISE@", &self.binary()?));
        Ok(())
    }
    pub fn activate(self, paths: &Paths) -> Result<()> {
        use std::io::{self, IsTerminal};
        if io::stdout().is_terminal() {
            let command = match self {
                Self::Fish => "guise activate fish | source",
                Self::Bash => r#"eval "$(guise activate bash)""#,
                Self::Zsh => r#"eval "$(guise activate zsh)""#,
            };
            println!("Run: {command}");
            return Ok(());
        }
        let exe = self.binary()?;
        let shim = self.quote(paths.shims.to_str().context("invalid shim path")?);
        self.completions()?;
        let script = match self {
            Self::Fish => include_str!("fish.fish").to_owned(),
            Self::Bash | Self::Zsh => format!(
                "{}\n{}",
                include_str!("common.sh"),
                if self == Self::Bash {
                    include_str!("bash.sh")
                } else {
                    include_str!("zsh.sh")
                }
            ),
        };
        println!(
            "{}",
            script.replace("@SHIMS@", &shim).replace("@GUISE@", &exe)
        );
        Ok(())
    }
    pub fn hook(self, paths: &Paths, c: &Config, action: &str, arg: Option<&str>) -> Result<()> {
        let mut out = String::new();
        ensure!(
            matches!(action, "use" | "renamed") || arg.is_none(),
            "unexpected argument"
        );
        let s = match action {
            "use" | "switch" => {
                let n = if action == "switch" {
                    let items: Vec<_> = c.profiles.keys().collect();
                    ensure!(!items.is_empty(), "no profiles");
                    items[dialoguer::Select::new()
                        .with_prompt("Profile")
                        .items(&items)
                        .interact()?]
                    .as_str()
                } else {
                    arg.context("usage: guise use PROFILE")?
                };
                self.assign(&mut out, "GUISE_SESSION_DISABLED", None);
                let selected = c.resolve(paths, Some(n))?;
                self.assign(
                    &mut out,
                    "GUISE_SESSION_OVERRIDE",
                    selected.profile.as_deref(),
                );
                selected
            }
            "off" | "auto" | "clear" => {
                self.assign(&mut out, "GUISE_SESSION_OVERRIDE", None);
                self.assign(
                    &mut out,
                    "GUISE_SESSION_DISABLED",
                    (action == "off").then_some("1"),
                );
                if action == "clear" {
                    // A deleted profile may still be referenced by a trusted project.
                    // Restore the shell without disabling independent shim resolution.
                    Selection::none("none")
                } else if action == "off" {
                    Selection::none("disabled")
                } else {
                    c.automatic(paths)?
                }
            }
            "deleted"
                if env::var("GUISE_SESSION_OVERRIDE").is_ok_and(|n| c.profile(&n).is_err()) =>
            {
                self.assign(&mut out, "GUISE_SESSION_OVERRIDE", None);
                c.automatic(paths)?
            }
            "renamed" => {
                let (old, new) = arg
                    .and_then(|v| v.split_once(','))
                    .context("expected old,new")?;
                if let Ok(current) = env::var("GUISE_SESSION_OVERRIDE") {
                    let (parent, environment) = crate::config::parts(&current);
                    let renamed = if parent == old {
                        Some(format!("{new}{}", &current[parent.len()..]))
                    } else if environment.is_some()
                        && (current == old || old.strip_prefix(':') == environment)
                    {
                        Some(format!("{parent}:{new}"))
                    } else {
                        None
                    };
                    if let Some(target) = renamed {
                        self.assign(&mut out, "GUISE_SESSION_OVERRIDE", Some(&target));
                        c.resolve(paths, Some(&target))?
                    } else {
                        c.resolve(paths, None)?
                    }
                } else {
                    c.resolve(paths, None)?
                }
            }
            "deleted" | "refresh" | "chdir" => c.resolve(paths, None)?,
            _ => bail!("invalid shell action"),
        };
        let plan = c.plan(paths, &s)?;
        if let Some(reason) = &plan.fallback_risk {
            eprintln!("guise: {reason}");
        }
        let old = managed();
        let keys: std::collections::BTreeSet<_> = plan.keys().cloned().collect();
        for k in old.difference(&keys) {
            if self == Self::Fish {
                writeln!(
                    out,
                    "if set -q _guise_saved_{k}; set -gx {k} \"$_guise_saved_{k}\"; else; set -eg {k}; end; set -eg _guise_saved_{k}"
                )?;
            } else {
                writeln!(
                    out,
                    "if [ \"${{_guise_saved_{k}+x}}\" = x ]; then export {k}=\"${{_guise_saved_{k}}}\"; else unset {k}; fi; unset _guise_saved_{k}"
                )?;
            }
        }
        for k in keys.difference(&old) {
            if self == Self::Fish {
                writeln!(out, "if set -q {k}; set -gu _guise_saved_{k} \"${k}\"; end")?;
            } else {
                writeln!(
                    out,
                    "if [ \"${{{k}+x}}\" = x ]; then _guise_saved_{k}=\"${{{k}}}\"; fi"
                )?;
            }
        }
        for k in &keys {
            self.assign(&mut out, k, plan.set.get(k).map(String::as_str));
        }
        let target = s.profile.as_deref();
        self.assign(&mut out, "GUISE_ACTIVE_TARGET", target);
        self.assign(
            &mut out,
            "GUISE_ACTIVE_PROFILE",
            target.map(|n| crate::config::parts(n).0),
        );
        self.assign(
            &mut out,
            "GUISE_ACTIVE_ENVIRONMENT",
            target.and_then(|n| crate::config::parts(n).1),
        );
        self.assign(
            &mut out,
            "GUISE_MANAGED_ENV",
            (!keys.is_empty())
                .then(|| keys.into_iter().collect::<Vec<_>>().join(":"))
                .as_deref(),
        );
        self.assign(
            &mut out,
            "GUISE_SHELL",
            Some(match self {
                Self::Fish => "fish",
                Self::Bash => "bash",
                Self::Zsh => "zsh",
            }),
        );
        if let Some(name) = s.profile.as_deref()
            && (action == "chdir"
                || (matches!(action, "use" | "switch" | "auto")
                    && crate::config::parts(name).1.is_some()
                    && std::io::stderr().is_terminal()))
            && env::var("GUISE_ACTIVE_TARGET")
                .or_else(|_| env::var("GUISE_ACTIVE_PROFILE"))
                .ok()
                .as_deref()
                != Some(name)
            && statusline_enabled(c.settings.statusline)
        {
            let tools = &c.profile(name)?.tools;
            let list = if tools.is_empty() {
                "none".into()
            } else {
                tools.join(", ")
            };
            let reason = match s.source.split_once(": ") {
                Some(("binding" | "project", file)) => {
                    let path = crate::output::statusline_path(paths, std::path::Path::new(file));
                    format!("via {path}")
                }
                _ => s.source.clone(),
            };
            let line =
                crate::output::statusline(name, &reason, &list, c.profile(name)?.color.as_deref());
            // Print from the shell after applying the plan, not into the hook's code stream.
            writeln!(out, "printf '%s\\n' {} >&2", self.quote(&line))?;
        }
        out.push_str("true\n");
        print!("{out}");
        Ok(())
    }
}
