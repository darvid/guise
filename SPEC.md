# Guise — MVP Technical Specification

**Version:** 0.1.0  
**Status:** Draft  
**Implementation:** Rust, single binary  
**Platforms:** macOS and Linux

## 1. Overview

Guise manages complete developer identities across command-line tools. A profile (personal, work, or client-a) contains tool configuration, authentication state, and environment variables. Switching profiles switches all enabled tools simultaneously. Profiles can be selected automatically by directory, manually per shell session, or explicitly for a subprocess.

**Mise manages your tools. Guise manages your identity.**

## 2. Objectives and scope

- Support Claude Code and Google Cloud CLI initially.
- Provision isolated configuration directories and delegate authentication to native tools.
- Support profile CRUD, directory bindings, session overrides, one-off execution, environment cleanup, diagnostics, and identity-aware shims.
- Integrate with mise without replacing its version management or modifying its shims.
- Support Bash, Zsh, and Fish.
- Make additional adapters straightforward to implement.

Non-goals: credential vaults, tool installation, remote synchronization, arbitrary profile inheritance, cross-profile sharing, executable plugins, Windows, and process/filesystem sandboxing. No daemon or database is required.

## 3. Domain model

- **Profile:** primary switching unit; unique name, optional description, enabled tools, tool settings, and environment variables.
- **Adapter:** declares executable names, configuration paths, environment requirements, conflicting variables, provisioning, login, and validation.
- **Binding:** associates a directory and its descendants with a profile; deepest matching binding wins.
- **Session override:** selects a profile for one shell without affecting other terminals.

```text
personal
├── claude
└── gcloud
work
├── claude
└── gcloud
client-a
├── claude
└── gcloud
```

### Profile environments

A target is a profile or one of its named environments. Use
`profile:environment`, `:environment` relative to the current
profile, or `profile:` to bypass its optional default environment.
There is no cross-profile inheritance or environment nesting.

Resolve the target before building the tool plan. Inherited tools
use the parent storage ID and merge runtime overrides. Independent
tools use the stable parent and environment IDs joined by a dot,
without copying parent credentials or settings. Environment variables
overlay parent variables. Reject automatic selection of explicit-only
targets, including trusted project references. Keep project files
reference-only. Purging an environment must not delete parent data.

Cloud project, account, region and context selection must be scoped
to a process rather than mutating shared active configuration.
Account assertions are diagnostics, not access control. Google CLI
account selection is independent of Application Default Credentials.

### Coding agents

Distribute the portable Guise skill through Vercel Skills. Installation
and updates are external to Guise. Do not install instructions, change
agent configuration or initiate authentication during discovery.

JSON inspection must not reveal custom environment values. Targeted
probes use the requested identity without changing the caller's shell.
`verify` requires independent account evidence for a match. A missing
expectation, mismatch, signed-out user, failed probe or unsupported
check must not produce exit zero. Additional expectations cannot
replace configured assertions. A project is not a principal, and an
account ID does not identify an assumed role. Never treat a verified
identity as approval for a subsequent command.

## 4. Configuration

Global configuration: `$XDG_CONFIG_HOME/guise/config.toml`, falling back to `~/.config/guise/config.toml`.

```toml
schema_version = 1
default = "personal"

[settings]
unconfigured = "deny"
resolver = "auto"

[profiles.personal]
description = "Personal projects"
tools = ["claude", "gcloud"]

[profiles.work]
description = "Work environment"
tools = ["claude", "gcloud"]

[profiles.work.gcloud]
project = "company-development"

[profiles.work.env]
APP_ENV = "development"

[profiles.client-a]
tools = ["claude", "gcloud"]

[bindings]
"~/src/personal" = "personal"
"~/src/work" = "work"
"~/src/clients/client-a" = "client-a"
```

Tool tables override adapter defaults. Configuration must not contain credentials. Profile names must match `^[a-z0-9][a-z0-9_-]{0,63}$` and be unique.

Optional project-level `guise.toml`:

```toml
profile = "work"
```

Project files may only reference existing global profiles. They cannot inject arbitrary environment variables, define adapters, execute commands, create profiles, or redirect credential directories. Explicit trust is required; trust is bound to canonical path and content hash. Changed files invalidate trust.

## 5. Filesystem layout

```text
~/.config/guise/config.toml
~/.local/share/guise/shims/claude
~/.local/share/guise/shims/gcloud
~/.local/state/guise/trust.toml
~/.claude-personal/
~/.claude-work/
~/.claude-client-a/
~/.config/gcloud-personal/
~/.config/gcloud-work/
~/.config/gcloud-client-a/
```

Respect XDG configuration, data, and state roots for Guise and gcloud. Claude directories must default to `~/.claude-<profile>`. Provisioning is idempotent, creates new directories with mode `0700`, and never modifies existing default `~/.claude` or gcloud configuration automatically.

## 6. Tool adapters

### 6.1 Claude Code

- Adapter and executable: `claude`.
- Configuration directory: `~/.claude-<profile>`.
- Set `CLAUDE_CONFIG_DIR` to the absolute profile directory before execution.
- Optional explicit override: `[profiles.work.claude]` with `config_dir = "~/.claude-work"`.
- Provision the directory when the adapter is enabled; preserve existing files.
- Delegate authentication to Claude Code, using a supported native login command or interactive launch.
- Never copy default credentials or share authentication files automatically.
- Preserve profile-specific sessions and settings where supported.

```bash
guise exec work -- claude
guise login work claude
```

Default subscription authentication must sanitize conflicting inherited variables, including `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, and `CLAUDE_CODE_OAUTH_TOKEN`. Review provider-selection variables as part of adapter validation; Bedrock and Vertex authentication are outside MVP scope.

**Release gate:** verify actual credential isolation on macOS and Linux, including system keychain behavior. Authenticate two distinct accounts, verify identities, switch repeatedly, run concurrent sessions, restart shells, and log out of one profile without affecting the other. Separate directories alone are not proof of separate credentials. Report unsupported isolation rather than claiming success.

### 6.2 Google Cloud CLI

- Adapter and executable: `gcloud`.
- Directory: `$XDG_CONFIG_HOME/gcloud-<profile>` or `~/.config/gcloud-<profile>`.
- Set `CLOUDSDK_CONFIG` to the absolute directory.
- Optional `project` setting maps to `CLOUDSDK_CORE_PROJECT`.
- Delegate authentication to native commands.

```bash
guise login work gcloud
guise exec work -- gcloud auth login
guise exec work -- gcloud auth application-default login
```

Application Default Credentials (ADC) are separate from CLI login. When the profile-specific `application_default_credentials.json` exists, expose its absolute path through `GOOGLE_APPLICATION_CREDENTIALS`. Do not point this variable at a nonexistent file.

Sanitize or replace inherited overrides as appropriate:

```text
CLOUDSDK_CONFIG
CLOUDSDK_ACTIVE_CONFIG_NAME
CLOUDSDK_CORE_ACCOUNT
CLOUDSDK_CORE_PROJECT
CLOUDSDK_AUTH_CREDENTIAL_FILE_OVERRIDE
CLOUDSDK_AUTH_ACCESS_TOKEN
GOOGLE_APPLICATION_CREDENTIALS
GOOGLE_CLOUD_PROJECT
GCLOUD_PROJECT
```

Validate separate credential databases, accounts, projects, ADC files, and concurrent execution. Strict isolation must not silently fall back to another profile's ADC. SDK-specific fallback behavior must be tested and documented; environment variables alone cannot guarantee isolation for every SDK.

## 7. Profile resolution

Precedence, highest first:

1. Explicit command override.
2. Manual shell-session override.
3. Nearest trusted project configuration.
4. Deepest matching global directory binding.
5. Global default.
6. No active profile.

Invalid explicit selections fail rather than falling through. Expand home references, canonicalize paths where possible, and compare complete path components. `/src/workshop` must not match `/src/work`. Untrusted project configuration must report a trust requirement rather than silently selecting an identity.

`guise use work` persists across directory changes in the current shell until `guise auto`. `guise exec work -- command` affects only the command and descendants.

## 8. Environment management

```rust
pub struct EnvironmentPlan {
    pub profile: Option<String>,
    pub set: BTreeMap<OsString, OsString>,
    pub unset: BTreeSet<OsString>,
}
```

Combine profile variables, adapter-generated variables, conflicting variable removals, and cleanup of previously managed values. Validate the entire plan before applying it. Adapter-owned authentication variables must not be silently overridden by arbitrary profile environment settings.

On switch, restore or remove previously managed variables, sanitize conflicting credentials, apply the new plan, and update shell metadata. Preserve original shell values for restoration when Guise is disabled. Never persist sensitive environment snapshots or print secret values.

Shims and `exec` apply plans directly to child processes without relying on shell hooks. Already-running processes are unaffected by subsequent switches.

## 9. CLI interface

```bash
# Setup
guise init
guise activate zsh
guise activate bash
guise activate fish

# Profiles
guise create personal
guise create work --tools claude,gcloud
guise list
guise show work
guise add work claude
guise remove work claude
guise delete work
guise delete work --purge

# Selection
guise use work
guise switch
guise auto
guise off
guise current

# Bindings
guise bind work
guise bind work ~/src/work
guise unbind ~/src/work
guise bindings

# Execution and authentication
guise exec work -- claude
guise exec personal -- gcloud projects list
guise exec work -- python app.py
guise login work claude
guise login work gcloud
guise login gcloud

# Inspection and maintenance
guise status
guise explain
guise env
guise doctor
guise which claude
guise reshim
guise shims
guise trust
guise untrust
```

`bind` defaults to the current directory. `login` may omit the profile when one is active. `delete` preserves tool directories by default; purge requires explicit confirmation and safe path validation. `reshim` is idempotent. Provide JSON output for status, list, and current. `env` must redact credentials by default.

## 10. Shell integration

A standalone executable cannot mutate its parent shell. `guise activate <shell>` emits shell integration defining a function that intercepts `use`, `switch`, `auto`, and `off`; other commands delegate to the binary.

```bash
eval "$(guise activate zsh)"
```

Do not modify startup files without approval. Resolve on activation and directory changes, preserve existing hooks, avoid unnecessary reevaluation, and never make network calls during prompt rendering.

- Zsh: `chpwd` and prompt hooks.
- Bash: `PROMPT_COMMAND` and directory-change handling; test compound commands and document limitations for arbitrary SDK invocations before hooks run.
- Fish: PWD variable events and shell functions.

Illustrative shell-local state: `GUISE_SESSION_OVERRIDE`, `GUISE_ACTIVE_PROFILE`, `GUISE_SESSION_DISABLED`, `GUISE_MANAGED_ENV`. No global active-profile state file. Shims resolve independently to cover stale shell-hook state.

## 11. Mise integration

Mise owns installation, versions, executable resolution, tasks, and development environments. Guise owns identity selection, configuration directories, credential environment, and identity-aware dispatch.

Guise must never modify mise-generated shims or installation directories. Its own shim directory (`$XDG_DATA_HOME/guise/shims`) precedes mise and underlying binaries on PATH, including after mise activation updates PATH.

Prefer symlinks to the Guise executable, dispatching by invocation name.

Resolver modes:

| Mode | Behavior |
|---|---|
| auto | Prefer mise resolution, otherwise PATH |
| mise | Require mise resolution |
| path | PATH only |

Use a supported mechanism such as `mise which` to resolve the executable and preserve the directory-selected version. Where mise environment initialization is needed, ensure identity variables are applied last. Remove Guise shims from resolution searches, reject self-references, and detect recursion.

```text
claude invocation
  → Guise shim
  → resolve profile and validate tool
  → resolve underlying executable through mise or PATH
  → build and sanitize environment
  → exec actual binary
```

Use Unix process replacement to preserve arguments, terminal I/O, signals, and exit status.

Mise tasks inherit the active environment or resolve through shims where applicable:

```bash
guise use work
mise run deploy
guise exec work -- mise run deploy
```

Task-specific environment overrides and PATH changes may bypass isolation; test and document supported paths.

## 12. Adapter architecture

Compiled-in adapters share a common interface. The core must not branch on tool-specific behavior.

```rust
pub trait ToolAdapter: Send + Sync {
    fn id(&self) -> &'static str;
    fn executables(&self) -> &'static [&'static str];
    fn provision(&self, context: &AdapterContext) -> Result<()>;
    fn environment(&self, context: &AdapterContext)
        -> Result<EnvironmentPlan>;
    fn login_command(&self, context: &AdapterContext)
        -> Result<CommandSpec>;
    fn validate(&self, context: &AdapterContext)
        -> Result<Vec<Diagnostic>>;
}

pub struct AdapterContext {
    pub profile: String,
    pub home_dir: PathBuf,
    pub config_home: PathBuf,
    pub settings: toml::Table,
}
```

Register adapters by identifier and executable name. Adding a tool requires an implementation, registration, and adapter-specific tests, not changes to profile resolution or shell dispatch.

## 13. Repository structure and dependencies

```text
guise/
├── Cargo.toml
├── Cargo.lock
├── mise.toml
├── README.md
├── SPEC.md
├── src/
│   ├── main.rs
│   ├── lib.rs
│   ├── cli/             # profile, binding, execution, diagnostics
│   ├── config/          # schema, store
│   ├── profile/         # resolver
│   ├── adapters/        # claude.rs, gcloud.rs
│   ├── environment/     # plan, sanitize
│   ├── shell/           # bash, zsh, fish
│   ├── execution/       # mise, path
│   ├── shims.rs
│   ├── trust.rs
│   └── paths.rs
├── tests/
│   ├── fixtures/
│   ├── profiles.rs
│   ├── resolution.rs
│   ├── isolation.rs
│   ├── shell.rs
│   └── mise.rs
└── docs/adapters.md
```

Suggested dependencies: clap, serde, serde_json, toml, toml_edit, directories, thiserror, anyhow, inquire, which, fs4, tempfile. Prefer synchronous execution and a single Cargo package. No Tokio, database, or daemon needed.

## 14. CLI UX

Minimal, predictable output; interactive selection via arrow keys and Enter.

```text
$ guise create work --tools claude,gcloud
✓ Created profile work
  claude  ~/.claude-work
  gcloud  ~/.config/gcloud-work

$ guise use work
✓ Switched to work
  claude · gcloud

$ guise status
● work
  Source: directory binding
  Path:   ~/src/work

  TOOL     CONFIGURATION
  claude   ~/.claude-work
  gcloud   ~/.config/gcloud-work

  Resolver: mise
```

`explain` reports resolution candidates and selected source. `doctor` checks configuration, shell integration, mise availability, shim ordering, and directory existence. Distinguish configured from authenticated; network-based identity verification must be opt-in.

## 15. Security

- Fail closed when a registered tool is missing from an active profile. Explicit `unconfigured = "passthrough"` permits native behavior. No active profile or `off` also permits native behavior.
- Never silently reuse another profile's credentials, copy tokens, upload telemetry, or persist sensitive snapshots.
- Validate profile names, reject path traversal, use restrictive permissions, atomic writes, and file locks for concurrent mutations.
- Purge must reject unexpected symlinks and unsafe paths; do not recursively delete arbitrary directory overrides.
- Trust repository configuration by canonical path and content hash.
- Guise is not a sandbox: direct binaries, malicious local processes, SDK-specific discovery, and application-managed keychains can bypass its mechanisms. Document these boundaries.

## 16. Performance targets

| Operation | Target |
|---|---:|
| Profile resolution | <10 ms |
| Environment plan generation | <5 ms |
| Unchanged shell hook | <5 ms |
| Shim dispatch excluding mise | <20 ms |
| Cold CLI startup | <30 ms |

Benchmark release builds on macOS and Linux. Measure mise subprocess overhead separately. No network requests during normal resolution or dispatch.

## 17. Testing strategy

**Unit:** name validation, schema and mutation, binding precedence, trust, environment plans, credential sanitization, path derivation, missing profiles/tools, recursion.

**Integration:** mock executables reporting effective environments; switch both directions, nested bindings, independent terminals, concurrent execution, one-off overrides, original environment restoration, deletion without credential loss, mise and PATH resolution, argument and exit-code preservation.

**Shell:** actual Bash, Zsh, Fish sessions; initialization, manual and automatic switching, compound commands, nested shells, mise startup ordering, cleanup, hook preservation.

**Live authentication:** separate Claude accounts, concurrent sessions, restart persistence, logout isolation and macOS keychain behavior; separate gcloud accounts, projects and ADC files, SDK authentication and fallback behavior. Use explicitly provisioned accounts; never run live authentication tests automatically in public CI.

**Manual test results:** The user confirmed that switching profiles
selected the expected live accounts in Claude Code and Codex.
Concurrent sessions, shell restarts, independent logout and keychain
behavior across platforms remain unconfirmed. These results do not
cover other adapters or close the full release gate.

## 18. Implementation milestones

1. **Core configuration:** Rust project, schema, XDG paths, CRUD, bindings, deterministic resolver.
2. **Adapters:** registry, Claude and gcloud, provisioning, environment plans, native login. Prototype Claude credential isolation early.
3. **Execution and mise:** arbitrary subprocess execution, PATH and mise resolution, shims, recursion prevention, Unix exec semantics.
4. **Shell integration:** Zsh, Bash, Fish, overrides, directory switching, environment restoration.
5. **Hardening:** status, explain, doctor, picker, trust, integration and live tests, benchmarks.
6. **Distribution:** macOS and Linux ARM64/x86-64 binaries, GitHub releases, mise installation, setup and adapter documentation.

## 19. Acceptance criteria

```bash
guise create personal --tools claude,gcloud
guise create work --tools claude,gcloud
guise login personal claude
guise login work claude
guise login personal gcloud
guise login work gcloud
guise bind personal ~/src/personal
guise bind work ~/src/work

cd ~/src/personal
claude
gcloud auth list

cd ~/src/work
claude
gcloud auth list

guise use personal
guise use work
guise auto
guise exec personal -- claude
```

Each ordinary invocation selects the expected profile without extra arguments. Claude uses `~/.claude-personal` and `~/.claude-work`; gcloud uses `~/.config/gcloud-personal` and `~/.config/gcloud-work` (or XDG equivalent). Mise versions remain intact, terminals operate independently, and no switch silently reuses another profile's credentials. Live credential-isolation release gates must pass or limitations must be explicitly reported.

## 20. Future roadmap

Adapters: Codex, AWS, GitHub CLI, Kubernetes, Azure, Docker, Terraform, SSH, Git. Capabilities: declarative custom adapters, arbitrary inheritance, cross-profile references, selective sharing, import/migration, secret manager integration, identity assertions, production safeguards, agent policies, prompt integration, and profile-aware mise tasks.

Preserve the core abstraction: one profile represents a complete working identity.

## 21. Open technical questions

- Claude Code keychain isolation and native login behavior must be verified against supported versions on both platforms.
- gcloud ADC fallback behavior must be tested with representative SDKs, especially when no profile-specific ADC exists.
- Mise activation and task PATH ordering must be tested against supported versions.
- Bash cannot guarantee that every arbitrary command after every possible directory change sees updated shell variables; document supported paths and use explicit execution when necessary.

These are implementation validation requirements, not claims of already-tested behavior.
