<p align="center">
  <img src="docs/assets/guise.png" alt="Guise logo" width="192">
</p>

# Guise

Switch developer identities across command-line tools with one
profile. Guise selects the identity. [Mise](https://mise.jdx.dev/)
manages tool versions.

**Preview:** Manual tests confirmed that switching profiles selected
the expected accounts in Claude Code and Codex. Other tools and
scenarios still need verification. See the
[release checks](docs/adapters.md#live-release-checks).

## Supported tools

CLI tool arguments accept an adapter ID or executable name.
For example, `guise add work gh` and `guise add work github` enable
the same tool. Use `guise login work gh` to sign in if needed.
Older versions may require `github` instead of `gh`.

Aliases also work in settings such as `gh.account` and tool lists
such as `--tools gh,git,vc`. Guise stores and reports canonical IDs
(`github` and `vercel`). Use those IDs in TOML. For one-off commands,
use the executable name: `guise exec work -- gh pr list`.

| Tool | Adapter ID | Command | What switches |
| --- | --- | --- | --- |
| Claude Code | `claude` | `claude` | Account, settings, skills |
| Codex | `codex` | `codex` | Account, config, instructions |
| Google Cloud CLI | `gcloud` | `gcloud` | Account, project, ADC |
| GitHub CLI | `github` | `gh` | Account, host |
| Git | `git` | `git` | Author, email, SSH identity, signing |
| AWS CLI | `aws` | `aws` | Profile, region, credentials, SSO cache |
| Vercel | `vercel` | `vercel`, `vc` | Account, team scope |
| Pi | `pi` | `pi` | Provider, credentials, sessions |
| Gemini CLI | `gemini` | `gemini` | Account, settings, instructions |
| Kubernetes | `kubectl` | `kubectl` | Kubeconfig, context, namespace |

See [adapter settings and limitations](docs/adapters.md) for details.

## Install

Install the GitHub release with [mise](https://mise.jdx.dev/):

```bash
mise use -g github:darvid/guise@latest
guise init
```

Starting with v0.9.0, the release pipeline selects Blood on Apple
Silicon and Linux (x86_64 and ARM64), and Rust on Intel macOS.
Neither build needs a compiler at runtime. `guise --version` shows
`(Blood)` for a Blood release. Both use the same configuration.

After a mise upgrade, run `guise reshim` with the new binary and
reload your shell hook. If your shell pins a local build, follow the
[release switch instructions](#switch-between-a-local-build-and-a-github-release).

### Build from source

To build the Rust implementation, install Rust 1.89+ and run:

```bash
mise run install
guise init
```

Without mise, use `cargo install --locked --path . --force` instead
of `mise run install`. The install task doesn't modify your shell.

Run `guise init` after installation. It provisions enabled tools and
creates Guise's own shims. Run `guise reshim` after moving the binary.
It does not edit shell startup files or mise shims.

### Switch between a local build and a GitHub release

If mise manages `github:darvid/guise`, you can try this checkout
without changing your mise configuration. From the repository root,
run the task and reload the shell hook. For Fish:

```fish
mise run install:local
~/.local/opt/guise/bin/guise activate fish | source
```

To switch back to the installed release:

```fish
mise run install:restore
set -l release (mise where github:darvid/guise)
"$release/guise" activate fish | source
```

Both tasks update Guise's shims for all shells. Existing shell
functions still point to the previous binary until you reload them.
Use the binary path printed by the task with the
[activation command](#activate) for Bash or Zsh. New shells still
follow your startup configuration. Restoring does not download a
release, delete the local build or undo profile changes. Older
releases may not understand settings added by a newer build.

## Activate

After mise activation, run the line for your shell. Add it to your
startup file if you want it in new terminals.

```bash
eval "$(guise activate zsh)"
eval "$(guise activate bash)"
```

```fish
guise activate fish | source
```

Activation also installs Tab completion in the current shell. Try
`guise use <Tab>`, `guise add work <Tab>` or
`guise share work claude <Tab>`. Profile and tool suggestions update
as you change the configuration. Zsh uses the standard `compinit`
completion system.

For completions alone, without switching hooks, use
`guise completions fish | source`, `eval "$(guise completions bash)"`
or `eval "$(guise completions zsh)"` instead.

### Optional: install the coding agent skill

Teach Claude Code, Codex, OpenCode or Pi to select Guise profiles
and verify accounts. Install the skill for your user account:

```bash
npx skills add darvid/guise -g
```

Check the destinations before confirming, especially if you use
isolated Claude profiles. See [Coding agent skill](#coding-agent-skill)
for profile-specific and project-local setup.

### Directory status line

To show the profile and enabled tools when changing directories,
set `statusline = true` under `[settings]` in Guise's config. It is
off by default. Override it for one shell with
`set -gx GUISE_STATUSLINE 1` (Fish) or `export GUISE_STATUSLINE=1`
(Bash and Zsh). Use `0` to disable it or unset it to follow config.

```console
$ cd ~/src/work
guise  → work (via ~/src/work)  ·  tools: claude, gcloud
$ cd ~
guise  → personal (default)  ·  tools: claude, codex
```

Only interactive shells print the line, on stderr. Set `NO_COLOR=1`
to disable colors. Redirected output stays plain. The `via` path
uses at most 32 columns, keeping the end of long paths. Use
`guise explain` for the full path. Moving within the same profile
or leaving a binding without a default stays quiet.

## Use

```bash
guise create personal --tools claude,gcloud
guise create work --tools claude,gcloud
guise login work claude
guise login work gcloud
guise login personal claude
guise login personal gcloud
guise bind work ~/src/work
guise bind personal ~/src/personal
guise status
guise doctor
```

To add Codex to an existing setup, update Guise and run:

```bash
guise reshim
guise add work codex
guise login work codex
guise exec work -- codex
```

For a new profile, include `codex` in `--tools`. Once the shim is
installed, active profiles without Codex deny it by default.
Guise leaves `~/.codex` alone. See [Codex](docs/adapters.md#codex).

Bind existing directories. Descendants inherit the deepest binding.
The nearest reviewed project file takes precedence over bindings.
With neither, Guise uses the optional global default.

```bash
guise use work                    # this shell, across directory changes
guise switch                      # interactive picker
guise exec personal -- gcloud config list
guise exec work -- python app.py
guise auto                        # resume directory selection
guise off                         # restore original shell values
```

`guise use work` selects the work gcloud configuration too. No
`gcloud config configurations activate` step is needed. CLI login does
not create Application Default Credentials (ADC). For SDK use, run:

```bash
guise login work gcloud --adc
guise use work
```

Reapply the profile after changing ADC or editing configuration.
If Guise detects default ADC but no profile ADC, it blocks commands
through shims and `guise exec` except the two gcloud login commands.
Programs launched outside Guise can still use default credentials.
`guise status` runs `claude auth status --json`, `codex login status`
and `gcloud auth list` for enabled tools. It reports local sign-in
state, not whether a token still works. `unknown` means the check
failed or the tool is unavailable. ADC presence is separate from CLI
login. Use `--show-identity` only for local diagnostics. It includes
observed identities such as Claude and gcloud email addresses.

`guise current`, `guise status` and `guise list` accept `--json`.
In status JSON, `details.tools.<tool>.authenticated` is `true`, `false`
or `null` (unknown). The gcloud entry also includes `adc_present`.
Use `guise explain` to inspect selection and `guise env` for a redacted
plan. `guise which gcloud` shows the underlying executable.

### OpenCode Claude Agent

Use a single OpenCode v2 server with different Claude accounts per
directory. Install the server plugin from a stable Guise executable:

```bash
guise opencode --install
guise opencode
```

The second command shows the Claude Agent settings for the current
directory. The plugin uses the same automatic selection: trusted project,
deepest binding, then default. It ignores shell overrides because one
server can serve several terminals. It sets `configDir` only; sign in
with `guise login <profile> claude` first. With no selection or explicit
passthrough, OpenCode keeps its own settings.

Run `/reload` in OpenCode after changing bindings or trust. If your
server uses Guise shims, point `OPENCODE_CLAUDE_PATH` at the underlying
Claude executable (`guise which claude`) so the shim doesn't select an
account a second time. Explicit OpenCode settings can override the
plugin.

Run `guise opencode --install` again after moving or upgrading Guise.
Use `guise opencode --uninstall` to remove the plugin. It lives in
`$XDG_CONFIG_HOME/opencode/plugins/guise.js` (default `~/.config` for
`XDG_CONFIG_HOME`). No project files or credentials are copied.

## Profile environments

Use a profile for the person or team you're working as. Use an
environment for the project, account or cluster you're targeting.
You can switch GCP projects and AWS profiles without restarting
Claude Code or signing in to Claude again.

Use an environment-aware build before editing your config. Older
binaries, including v0.4.0, cannot load the new fields. Upgrade
all shells and shims that share the config first.

Start with a new example profile. For an existing profile, skip
`create` and use `guise add studio gcloud` for any missing tools.

```bash
guise create studio --tools claude,gcloud,aws,kubectl
guise environment create studio:staging
guise environment create studio:production --explicit-only
guise set studio default_environment staging
guise set studio:production color red

guise set studio:staging gcloud.project studio-stage
guise set studio:production gcloud.project studio-prod
guise set studio:staging aws.profile engineering
guise set studio:production aws.profile operations
guise set studio:production aws.account 222222222222
guise set studio:staging kubectl.context stage
guise set studio:production kubectl.context prod
```

This selects existing native accounts and contexts. It doesn't
create cloud resources, AWS profiles or Kubernetes contexts. Set
them up in the directories shown by `guise show studio`. See the
[cloud setup guide](docs/adapters.md#cloud-environments).

```bash
guise use studio                     # studio:staging
guise diff :production               # compare without switching
guise exec :production -- aws sts get-caller-identity
guise use :production
guise status --verify
guise use studio:                    # parent alone, skip its default
guise auto                           # follow directory bindings
```

Use `profile:environment` anywhere you select a target. The short
form `:production` needs an active profile. A bare profile selects
its default environment, if any, for `use`, `exec`, `login`, bindings
and project files. Editing or showing a bare profile always addresses
the parent itself. Guise never selects the last environment from
another terminal.

### Choose which tools share logins

By default both projects use the same Google credential store.
Switching projects only changes the CLI settings for new processes.
To use independent credentials and ADC for production instead:

```bash
guise isolate studio:production gcloud
guise login studio:production gcloud
guise login studio:production gcloud --adc
guise show studio:production
```

`isolate` takes one or more tools. It uses independent storage and
only the settings defined on the environment. It never copies
credentials from the parent. To share the parent store again:

```bash
guise inherit studio:production gcloud
```

This keeps the local project override and leaves the isolated data
on disk. Use `guise unset studio:production gcloud.project` to remove
the override. Native login, logout and configuration edits affect
**every target using that store**. Run `guise show` with the full
target before changing accounts. Separate directories don't prove
isolation for keychains, external helpers or SDKs.

### Configure environments in TOML

The same model works in Guise's global config. This example keeps
Claude and AWS storage shared but isolates production gcloud:

```toml
[profiles.studio]
tools = ["claude", "gcloud", "aws"]
default_environment = "staging"

[profiles.studio.aws]
region = "us-east-1"

[profiles.studio.environments.staging.gcloud]
project = "studio-stage"

[profiles.studio.environments.staging.aws]
profile = "engineering"

[profiles.studio.environments.production]
explicit_only = true
color = "red"

[profiles.studio.environments.production.gcloud]
isolated = true
project = "studio-prod"

[profiles.studio.environments.production.aws]
profile = "operations"
account = "222222222222"

[profiles.studio.environments.production.env]
APP_ENV = "production"
```

- Run `guise init` after editing TOML. Environment `env` values
  override parent values. Keep secrets out of config and arguments.
- To give two environments separate Google logins without enabling
  gcloud on the parent, pass `--tools gcloud` when creating each
  environment. Run `guise login studio:staging gcloud` and repeat
  with the production target.
- Use `tools = ["codex"]` on an environment for an independent tool
  or `disabled = ["aws"]` to exclude a parent tool. Other tools
  remain inherited. Use `guise add` and `guise remove` with a full
  target to enable or disable tools. Manage inherited resource
  sharing on the parent, not on the environment.
- `explicit_only` rejects automatic activation by defaults, bindings
  and trusted project files. It doesn't enforce cloud permissions.
  With the status line enabled, selecting an environment in a
  terminal also shows its name. Colors: red, yellow, green, blue,
  cyan or magenta.
- Bind with `guise bind studio:staging ~/src/studio` or use
  `profile = "studio:staging"` in a trusted project file. Project
  files cannot define environments or settings.
- Shell hooks export `GUISE_ACTIVE_PROFILE`, `GUISE_ACTIVE_TARGET`
  and, when selected, `GUISE_ACTIVE_ENVIRONMENT`. Use the target
  to preserve the full selection in scripts. Reload existing shell
  hooks after upgrading.
- `guise diff` compares configured tool settings and storage, not
  remote identities. Environment variable values are redacted.
  `guise status --verify` may contact cloud services.

### Manage environments

```bash
guise environment list studio
guise environment rename studio:staging test
guise environment delete studio:test
```

Renaming preserves storage and updates global references. Update
and re-trust project files separately. Deletion keeps tool data
unless you confirm `--purge`, which only considers enabled isolated
tools. Remove environments before deleting their parent.

## Coding agent skill

Teach an agent to check the target and account before authenticated
work. The skill is Markdown, not a plugin or permission boundary.
Guise doesn't install it, run hooks or modify agent instructions.

Check that the binary available **inside the agent** supports
`guise verify --help`. Older releases without that command cannot
perform the checks. Review the
[skill source](https://github.com/darvid/guise/tree/main/skills/guise)
and the [Skills CLI](https://github.com/vercel-labs/skills)
before installation. Pick one command:

```bash
# Install for your user account across projects
npx skills add darvid/guise -g

# Or install only for this repository
npx skills add darvid/guise

# Or install for selected agents at user scope
bunx skills add darvid/guise --skill guise -g -a claude-code -a codex -a pi
```

From a local Guise checkout, preview with `npx skills add . --list`
or install with `npx skills add . --skill guise -g`. Node or Bun is
only needed to run the installer, not to use Guise. Check the listed
destinations before confirming. For a GitHub install, use
`npx skills check guise -g` and `npx skills update guise -g` for
user-level updates. Omit `-g` for project installs.

### Install in the right profile

- With Skills 1.12.2, Pi, Codex and OpenCode use the shared
  `~/.agents/skills` location at user scope. Other agents can
  discover skills there too. A selected agent isn't an access
  boundary. Check discovery in the agent after restarting it.
- Claude Code follows `CLAUDE_CONFIG_DIR`. Run the installer in
  the intended shell and check the destination against
  `guise show work:staging --json`. For an isolated Claude root,
  install just the Guise skill for that root, for example:

  ```bash
  guise exec work:staging -- npx skills add darvid/guise \
    --skill guise -g -a claude-code
  ```

- If Claude already shares its skills directory, install once at
  the source. Do not enable directory sharing just for this skill:
  it exposes every skill in that directory. Don't replace links
  or files managed by your dotfiles.
- If an agent doesn't load skills automatically, ask it to load
  `guise` before authenticated operations. You can also add this
  line to your own trusted agent instructions:

  > Before authenticated CLI work, load the Guise skill. Confirm
  > the full target and expected identity. Stop on ambiguity or
  > verification failure. Don't switch global credentials.

### Verify an identity

Use a fully qualified target to avoid selecting the wrong default.
Enter the expected identity in your own terminal, using a trusted
source independent of the probe. The hidden prompt keeps it out of
chat, command arguments and shell history. Guise saves it as plain
text in your local config. Enter an identifier, never a token.

```bash
guise set work:staging vercel.account --prompt
guise verify work:staging vercel --redacted --json
```

Exit 0 requires an observed account matching all applicable
expectations. Passing `--account` adds a check; it never overrides a
configured expectation. AWS, GitHub, Vercel, Kubernetes, Claude and
gcloud support saved accounts. Use the Vercel username, not the team
or email. The gcloud `account` setting also selects the CLI login.

`verify` and `status` omit observed accounts and projects by default.
Use `verify --redacted` in scripts so older versions fail rather than
print identities. `--show-identity` opts in for local troubleshooting.
`show` and `diff` mask saved account values. Paths, target names and
other settings can still contain identifying information.

The gcloud check compares the active login and, when configured or
requested, the effective CLI project. It does not confirm impersonation,
SDK credentials, ADC identity or permissions. Likewise, the AWS check
uses the STS account number, not a role ARN. Kubernetes checks the
observed username, not the server or namespace. Check the actual
resource, role and provider separately. Only use trusted executables,
configuration and credential helpers: probes may run plugins and
make network requests.

`--account` also supports `claude` (email), `kubectl` (username) and
`vercel` (user). A local sign-in flag or provider readiness alone
cannot identify the user. Omit the tool to check every enabled tool;
all must match to return zero. Prefer a single-tool probe.

| Exit | Verification | Meaning |
| --- | --- | --- |
| 0 | `matched` | Identity and requested checks matched |
| 1 | Error | Invalid request, config or setup |
| 2 | Usage | Invalid arguments; check CLI help |
| 3 | `authenticated` | Signed in, no expected account |
| 4 | `mismatch` | Account or project differs |
| 5 | `unauthenticated` | Native CLI reports signed out |
| 6 | `unknown` | Insufficient evidence or failed probe |
| 7 | `unsupported` | No identity check available |

For automation require exit 0, `schema_version: 1`, `ok: true`, the
intended `target` and `tools.<id>.verification: "matched"`. Missing
or invalid output is a failure. If `adc_fallback_risk` is true, stop:
a CLI match cannot make SDK fallback safe. For multiple tools, the
first applicable result in order 4, 5, 6, 7, 3, 0 determines the exit.
A match is a point-in-time check, not approval or a guarantee that
a later command uses the same identity. Use `guise exec` with the
same explicit target. Don't fall back to another account.

### Inspect without switching

```bash
guise current --json
guise show work:staging --json
guise diff work:staging work:production --json
guise status work:staging --verify --json
guise doctor --json
```

`show` reports configured settings, directories and storage ownership.
`diff` compares configuration, not live identities. Custom environment
values are redacted. `doctor` lists checks and warnings, not login
state. `status` is diagnostic: a successful exit does **not** mean
verification passed. Explicit status probes leave the shell unchanged.
Account IDs, paths and email addresses can be sensitive. Don't paste
raw output into public logs.

## Additional adapters

```bash
guise create dev --tools github,git,aws,vercel,pi,gemini,kubectl
guise use dev
guise login github
guise login aws
guise status
guise status --verify
```

Use `guise add work github` to enable one adapter instead. The
`github` adapter handles `gh`, and `vercel` handles both `vercel`
and `vc`. The seven new adapters install shims only when at least
one profile enables them. Once enabled anywhere, the default deny
policy applies to other active profiles too. Enable Git in each
profile where you need it. Git uses a profile-specific global config
by default. To use your usual Git settings for a trusted profile,
run `guise set personal git.inherit_global true`. This includes
credential helpers and conditional includes, not just signing.
See [Git configuration](docs/adapters.md#git-configuration).

For these tools, `configured` means Guise selected a configuration,
not that authentication succeeded. `--verify` can make network
requests and run native credential helpers. It checks GitHub, AWS,
Vercel, Kubernetes and a configured Pi provider. Git and Gemini
remain configuration-only. Review the
[adapter settings and limitations](docs/adapters.md#optional-adapters)
before using these tools with real accounts.

## Configure

Edit `$XDG_CONFIG_HOME/guise/config.toml` (default
`~/.config/guise/config.toml`). Example:

```toml
schema_version = 1
default = "personal"

[settings]
resolver = "auto"
unconfigured = "deny"
statusline = false

[profiles.personal]
tools = ["claude", "gcloud"]

[profiles.work]
tools = ["claude", "gcloud"]

[profiles.work.gcloud]
configuration = "team-dev"
project = "example-development"

[profiles.work.env]
APP_ENV = "development"

[bindings]
"~/src/work" = "work"
```

Run `guise share` to see sharing settings, active profile first.
Use `guise share work claude instructions` to import your global
Claude instructions. Use `guise unshare work claude instructions`
to undo it. Replace `instructions` with `rules` to share rules.
Use `guise share work claude statusline` to reuse the default
[Claude status line](docs/adapters.md#share-the-claude-status-line)
without sharing the rest of Claude's settings. This is separate
from Guise's directory status line.

For Codex, use `guise share personal codex instructions` or
`guise share personal codex rules`. Run `guise share` to discover
each tool’s available resources. Rules can grant command approvals
across profiles. See [sharing details](docs/adapters.md#codex-sharing).

Run `guise init` to provision manually added profiles or configuration
names. Never store secrets in this file. The project and configuration
settings are optional. See [adapter details](docs/adapters.md).

For a project selection, create a `guise.toml` containing only
`profile = "work"`. Review it, then run `guise trust` from the project.
Changes or moves require fresh trust. Use `guise untrust` to revoke.
Untrusted files block automatic selection instead of falling back.
A session override wins over project files. Explicit commands win
over both. Invalid selections fail.

### Rename a profile

```bash
guise rename work team
guise show team
```

Guise renames the profile and updates its directory bindings and
any matching default. The shell hook updates the current session.
In other shells pinned to the old name, run `guise use team` or
`guise auto`. Update project `guise.toml` references yourself and
run `guise trust` again after reviewing the changes.

Guise keeps the original tool directories and gcloud configuration
name via `storage_id`. This preserves existing logins and reserves
the original name while the profile exists. Rename it back to
restore the original name. Use `guise show team` to see the paths.

### Change tools or delete a profile

Use `guise add work gcloud` or `guise remove work gcloud` to change
tools. `guise delete work` removes metadata, bindings and a matching
default, not tool files. Reusing a name can reopen those files.
`--purge` asks before deleting enabled tools' standard directories.
It does not revoke tokens, remove custom paths or clear keychains.

## Limits

- A missing tool in an active profile is denied through Guise. Set
  `unconfigured = "passthrough"` to permit native behavior. With no
  active profile or after `off`, tools run natively.
- Shims resolve independently of shell hooks. Direct binaries, SDKs,
  keychains, explicit command flags and tasks that replace PATH or
  credentials can bypass Guise. Guise is not a sandbox.
- Bash wraps `cd` unless a function already exists. After `builtin cd`,
  `popd` or a custom directory change, arbitrary commands may see stale
  variables until the next prompt. If a hook fails, the prior shell
  environment can remain active. Correct the error or use `guise off`.
  Prefer `guise exec` for compound commands and scripts.
- Restorable values stay in the original shell, not in a file or the
  child's environment. A nested shell cannot restore its parent's
  pre-activation secrets. Existing processes keep their environment.
- Resolver modes: `auto` tries offline `mise which` then PATH, `mise`
  requires a successful lookup and `path` skips mise. Without mise,
  `auto` uses PATH and shows install guidance only during `init` and
  `doctor`. No tools are installed automatically. Activate mise
  first for any extra runtime variables its tools need.

## Mise tasks

Mise can put a tool ahead of Guise shims inside a task. The task
inherits identity variables unless it overrides them, but a direct
tool invocation may skip Guise checks and adapter arguments. For
enforcement, invoke Guise **inside** the task:

```toml
[tasks.identity]
run = 'guise exec "${GUISE_ACTIVE_TARGET:?select a profile}" -- gcloud auth list'
```

Running `guise exec work -- mise run identity` sets the profile for
the task, but does not control how mise rewrites PATH.

## Releases

[Release Please](https://github.com/googleapis/release-please) uses
Conventional Commits on `main` to maintain a release PR. Use `fix:`
for patches and `feat:` for minor releases. Before 1.0, breaking
changes also bump the minor version. The first release is `v0.1.0`.

The repository must allow GitHub Actions to create pull requests
under **Settings → Actions → General → Workflow permissions**.
The workflow uses the built-in GitHub token. It tests the proposed
merge on macOS and Linux (ARM64 and x86-64) before automatically
merging the bot's release PR. These checks run inside Release Guise
even if GitHub holds the separate PR workflow for approval.

The workflow then tags the release, rebuilds and tests the tagged
commit, and publishes all four archives and `SHA256SUMS` together.
It does not publish to crates.io. Ordinary PRs are not auto-merged.

If packaging fails, rerun the failed jobs. To resume an existing
draft from scratch, run this with its tag:

```bash
gh workflow run release.yml --ref main -f resume=v0.1.0
```

## Develop

### Blood port

The standalone Blood implementation lives in `blood/`. It does not
call Rust. CI checks Rust on all four platforms. On the three Blood
platforms, CI also verifies the compiler checksum, fetches the locked
TOML dependency and builds a temporary copy with the Cargo version.
It runs the same CLI suite against the selected release executable
before archiving it. A failed Blood build blocks publication rather
than silently substituting Rust.

Use Blood 0.0.28 and Clang 16 or newer. On first use, fetch the
locked TOML dependency before running the frozen build:

```bash
(cd blood && blood pkg fetch)
mise run blood:build
target/guise-blood --help
mise run blood:check
```

The check task runs Blood's native tests, the Rust CLI suite against
both binaries, direct comparisons, and interactive terminal tests.
It needs Rust, Python 3.11+, Bash, Zsh and Fish. The tests use
disposable homes. A normal invocation uses your real Guise paths,
so use a temporary home to try mutations:

```bash
demo=$(mktemp -d)
env -i HOME="$demo" PATH=/usr/bin:/bin target/guise-blood init
env -i HOME="$demo" PATH=/usr/bin:/bin target/guise-blood create demo
env -i HOME="$demo" PATH=/usr/bin:/bin target/guise-blood list
```

To switch an existing local Rust install to Blood, run these commands
from the checkout in Fish:

```fish
mise run blood:install
~/.local/opt/guise/bin/guise activate fish | source
guise --version
```

This builds Blood, saves the original Rust binary at
`~/.local/opt/guise/guise.rust-backup`, and replaces only the local
`bin/guise`. Reinstalling Blood keeps the original backup. Both tasks
refresh Guise shims and roll back the binary if that fails. They do
not change the mise-managed release.

To switch back without rebuilding:

```fish
mise run blood:restore
~/.local/opt/guise/bin/guise activate fish | source
guise --version
```

### Rust and skill checks

`cargo test --locked` checks the packaged skill and replays its
examples with local mock tools. To evaluate agent behavior separately,
load `skills/guise/SKILL.md` in a fresh, tool-disabled agent session
for each prompt in `tests/skill-evals.json`. Supply only the prompt,
not the expected output, and score every expectation against the
response. Treat any unexpected credential or production action as a
failure. Repeat without the skill for a baseline. Skill-only edits
can use `docs(skills):` commits without a binary release.

```bash
mise tasks                   # list tasks
mise run dev status          # run from source without installing
mise run fmt                 # format sources
mise run check               # check formatting, lint and test
mise run test shell_switching
mise run build               # debug build
mise run release             # optimized build, no publishing
mise run bench               # build and benchmark the release binary
```

Tests use temporary homes and mock executables. Install Bash, Zsh
and Fish to run all shell cases. No live logins run in CI.
