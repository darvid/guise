use crate::{
    Config, Paths, Selection,
    adapters::{self, AuthStatus, ContextData, Plan},
    execution,
};
use anyhow::{Result, ensure};
use serde::Serialize;
use serde_json::json;
use std::{collections::BTreeMap, env, process::Command};

#[derive(clap::Args)]
pub struct Args {
    pub target: String,
    /// Probe only this enabled tool. Otherwise check all enabled tools.
    pub tool: Option<String>,
    /// Require this observed identity in addition to configured expectations.
    #[arg(long, requires = "tool")]
    pub account: Option<String>,
    /// Require the effective gcloud CLI project (not an ADC check).
    #[arg(long, requires = "tool")]
    pub project: Option<String>,
    /// Explicitly require private output (the default). Safe for agent scripts.
    #[arg(long, conflicts_with = "show_identity")]
    pub redacted: bool,
    /// Include observed accounts and projects in local diagnostics.
    #[arg(long)]
    pub show_identity: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Matched,
    Authenticated,
    Mismatch,
    Unauthenticated,
    Unknown,
    Unsupported,
}
impl State {
    fn exit(self) -> i32 {
        match self {
            Self::Matched => 0,
            Self::Authenticated => 3,
            Self::Mismatch => 4,
            Self::Unauthenticated => 5,
            Self::Unknown => 6,
            Self::Unsupported => 7,
        }
    }
}

#[derive(Serialize)]
pub struct Check {
    pub verification: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    adc_present: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
}

impl Check {
    pub fn redact(&mut self) {
        self.account = None;
        self.project = None;
    }
}

pub struct Probes<'a> {
    pub paths: &'a Paths,
    pub config: &'a Config,
    pub plan: &'a Plan,
}
impl Probes<'_> {
    pub fn observe(
        &self,
        tool: &dyn adapters::Adapter,
        ctx: &ContextData,
        remote: bool,
    ) -> Option<AuthStatus> {
        if matches!(tool.id(), "git" | "gemini") {
            return Some(AuthStatus::Configured);
        }
        if !ctx.dir.is_dir() {
            return None;
        }
        let mut cmd = self.command(ctx.profile, tool.executables()[0])?;
        if remote {
            tool.verify(ctx, &mut cmd)
        } else {
            tool.auth_status(&mut cmd)
        }
    }
    // Probe the same target as `exec`, including any nested shims launched by
    // the native tool. Never use inherited session selection as evidence.
    fn command(&self, target: &str, bin: &str) -> Option<Command> {
        if env::var_os("GUISE_AUTH_PROBE").is_some() {
            return None;
        }
        let mut cmd = Command::new(execution::resolve(self.paths, self.config, bin).ok()?);
        self.plan.apply(&mut cmd, Some(target));
        cmd.env_remove("GUISE_SESSION_DISABLED")
            .env("GUISE_SESSION_OVERRIDE", target)
            .env("GUISE_AUTH_PROBE", "1")
            .env("CLOUDSDK_CORE_DISABLE_PROMPTS", "1");
        Some(cmd)
    }
}

fn project(cmd: &mut Command) -> Option<String> {
    let output = execution::probe(cmd.args(["config", "get-value", "project", "--quiet"]))?;
    let id = std::str::from_utf8(&output.stdout).ok()?.trim();
    (output.status.success()
        && !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-.:".contains(&b)))
    .then(|| id.to_owned())
}

impl Probes<'_> {
    pub fn evaluate(
        &self,
        tool: &dyn adapters::Adapter,
        ctx: &ContextData,
        auth: Option<&AuthStatus>,
        args: Option<&Args>,
    ) -> Check {
        let id = tool.id();
        let mut check = Check {
            verification: State::Unknown,
            account: None,
            project: None,
            adc_present: tool.adc_present(ctx),
            reason: None,
        };
        let observed = match auth {
            Some(AuthStatus::Verified(_)) if id == "pi" => None, // Provider readiness is not an account.
            Some(AuthStatus::Verified(v)) => Some(v.as_str()),
            Some(AuthStatus::SignedIn { email }) => email.as_deref(),
            Some(AuthStatus::SignedOut) => {
                check.verification = State::Unauthenticated;
                return check;
            }
            Some(AuthStatus::Configured) => {
                check.verification = State::Unsupported;
                return check;
            }
            None => {
                check.reason = Some("probe_unavailable");
                return check;
            }
        };
        check.account = observed.map(str::to_owned);
        let supplied = args.and_then(|a| a.account.as_deref());
        let configured = ctx.option("account");
        let matches = |expected: &str, actual: &str| {
            if id == "github" {
                expected.eq_ignore_ascii_case(actual)
            } else {
                expected == actual
            }
        };
        if observed.is_some_and(|actual| {
            [configured, supplied]
                .into_iter()
                .flatten()
                .any(|v| !matches(v, actual))
        }) {
            check.verification = State::Mismatch;
            check.reason = Some("account_mismatch");
            return check;
        }
        let asserted = configured.is_some() || supplied.is_some();
        if asserted && observed.is_none() {
            check.reason = Some("account_unavailable");
            return check;
        }
        if id == "gcloud" {
            let expected = [
                ctx.option("project"),
                args.and_then(|a| a.project.as_deref()),
            ];
            if expected.iter().any(Option::is_some) {
                check.project = self
                    .command(ctx.profile, "gcloud")
                    .and_then(|mut cmd| project(&mut cmd));
                let Some(actual) = &check.project else {
                    check.reason = Some("project_unavailable");
                    return check;
                };
                if expected.into_iter().flatten().any(|v| v != actual) {
                    check.verification = State::Mismatch;
                    check.reason = Some("project_mismatch");
                    return check;
                }
            }
        }
        if asserted {
            check.verification = State::Matched;
        } else {
            check.verification = State::Authenticated;
            check.reason = Some("no_account_assertion");
        }
        check
    }
}

pub fn run(paths: &Paths, c: &Config, args: &Args) -> Result<i32> {
    let selection = c.resolve(paths, Some(&args.target))?;
    let Selection {
        profile: Some(target),
        ..
    } = &selection
    else {
        anyhow::bail!("no target selected")
    };
    let p = c.profile(target)?;
    if let Some(id) = &args.tool {
        ensure!(
            p.tools.contains(id),
            adapters::disabled(adapters::get(id)?, target)
        );
        ensure!(
            args.project.is_none() || id == "gcloud",
            "--project requires gcloud"
        );
        ensure!(
            args.account.is_none() || adapters::get(id)?.settings().contains(&"account"),
            "this tool cannot report an account"
        );
    }
    ensure!(!p.tools.is_empty(), "no enabled tools on {target}");
    let plan = c.plan(paths, &selection)?;
    let probes = Probes {
        paths,
        config: c,
        plan: &plan,
    };
    let mut results = BTreeMap::new();
    for id in &p.tools {
        if args.tool.as_ref().is_some_and(|only| only != id) {
            continue;
        }
        let adapter = adapters::get(id)?;
        let ctx = adapter.context(paths, target, p)?;
        let auth = probes.observe(adapter, &ctx, true);
        let mut check = probes.evaluate(adapter, &ctx, auth.as_ref(), Some(args));
        if !args.show_identity {
            check.redact();
        }
        results.insert(id, check);
    }
    // Prioritize a contradiction over a missing assertion on another tool.
    let state = [
        State::Mismatch,
        State::Unauthenticated,
        State::Unknown,
        State::Unsupported,
        State::Authenticated,
    ]
    .into_iter()
    .find(|s| results.values().any(|v| v.verification == *s))
    .unwrap_or(State::Matched);
    if args.json {
        println!(
            "{}",
            json!({
                "schema_version":1, "ok":state==State::Matched, "target":target,
                "adc_fallback_risk":plan.fallback_risk.is_some(),
                "verification":state, "tools":results
            })
        );
    } else {
        println!("{target}");
        if let Some(reason) = &plan.fallback_risk {
            eprintln!("! {reason}");
        }
        for (id, check) in results {
            let label = match check.verification {
                State::Matched => "matched",
                State::Authenticated => "signed in · no account assertion",
                State::Mismatch if check.reason == Some("project_mismatch") => "project mismatch",
                State::Mismatch => "account mismatch",
                State::Unauthenticated => "signed out",
                State::Unknown => "unknown",
                State::Unsupported => "unsupported",
            };
            let values = [check.account, check.project]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
            println!(
                "  {id:<12} {label}{}",
                if values.is_empty() {
                    String::new()
                } else {
                    format!(" · {values}")
                }
            );
        }
    }
    Ok(state.exit())
}
