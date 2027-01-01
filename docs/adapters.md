# Tool adapters

## gcloud

Guise provisions a separate `$XDG_CONFIG_HOME/gcloud-<profile>` root
(default `~/.config/gcloud-<profile>`) and a native named configuration
inside it. Native names alone would share a credential database.
Guise sets both `CLOUDSDK_CONFIG` and `CLOUDSDK_ACTIVE_CONFIG_NAME`.
It creates the empty native INI with exclusive creation and never
overwrites it. It does not change the global active configuration.

The name defaults to the profile name, with underscores replaced by
hyphens and a `guise-` prefix for leading digits. Set `configuration`
in the profile's gcloud table to choose a different name within that
root. This does not import a configuration from another root. Changing
the name within a profile does not change that profile's credentials.
The optional `project` setting overrides the native project through
`CLOUDSDK_CORE_PROJECT`. Otherwise, use `gcloud config set project`.

Guise removes inherited account, project and authentication overrides.
It sets `GOOGLE_APPLICATION_CREDENTIALS` only for an existing profile
ADC file. If that file is missing and a default ADC file is visible,
Guise warns on shell activation. Shims and `guise exec` then permit
only `gcloud auth login` and `gcloud auth application-default login`
without extra arguments. Use `guise login work gcloud --adc` for the
latter. Other programs outside Guise may still read other files,
contact metadata services or ignore these variables. No general SDK
isolation guarantee exists.

Guise rejects symbolic links at declared private paths and hard links
to protected regular files, including Claude's `.credentials.json`
and gcloud's `credentials.db`. These checks do not scan arbitrary
nested caches or inspect system keychains.

## Cloud environments

Changing a target sets variables and command arguments for new
processes. It does not run `gcloud config set`, `aws configure` or
`kubectl config use-context` on each switch. Run `guise show studio`
and `guise show studio:production` to see exactly which directories
are shared. Isolated paths use the parent and environment storage
IDs separated by a dot, e.g. `~/.config/gcloud-studio.production`.
Renaming either keeps these IDs. Native gcloud configuration names
replace the dot with a hyphen.

### Google Cloud targets

Set any of these under `[profiles.studio.environments.staging.gcloud]`
or on the parent. Unspecified settings come from the parent when
storage is inherited. For example:

```toml
[profiles.studio.environments.staging.gcloud]
configuration = "engineering"
account = "developer@example.invalid"
project = "studio-stage"
region = "us-east1"
zone = "us-east1-b"
impersonate = "deploy@studio-stage.iam.gserviceaccount.com"
```

- `configuration` selects a named config in the current root.
  `account` selects a previously authenticated identity through
  `CLOUDSDK_CORE_ACCOUNT`. Neither separates credential databases.
- `region` and `zone` set `CLOUDSDK_COMPUTE_REGION` and
  `CLOUDSDK_COMPUTE_ZONE`. These are compute defaults, not a
  universal region for every service.
- `impersonate` sets `CLOUDSDK_AUTH_IMPERSONATE_SERVICE_ACCOUNT`.
  Grant the necessary IAM permissions separately. Status reports
  the active login, not proof of impersonation or access.
- CLI account selection and impersonation **do not switch ADC**.
  All targets sharing the root share its ADC file. Use
  `isolated = true` and provision ADC separately when needed.

### AWS and Kubernetes targets

Use `aws.profile` for a native profile in the selected AWS config.
A shared config can contain profiles for multiple roles and accounts.
`aws.region` sets both AWS region variables. `aws.account` is an
expected 12-digit ID checked by `guise status --verify`, not a
selector or an execution guard. Configure each missing SSO profile
in the correct root, for example:

```bash
guise exec studio:staging -- aws configure sso --profile engineering
guise exec studio:production -- aws configure sso --profile operations
guise login studio:production aws
```

For separate AWS files and CLI caches, run
`guise isolate studio:production aws` **before** setup.
See [AWS CLI](#aws-cli) for SDK limitations.

Use `kubectl.context` and `kubectl.namespace` to select existing
contexts and namespaces. Guise passes flags to kubectl rather than
changing the shared current context. For a separate kubeconfig,
isolate `kubectl` and populate the new config before use. See
[Kubernetes](#kubernetes) for client and plugin limitations.

## Claude Code

Guise sets `CLAUDE_CONFIG_DIR` to `~/.claude-<profile>`. An optional
`config_dir` in the profile's Claude table must be a separate directory
under HOME. Guise removes inherited API key, OAuth, base URL and
provider overrides. Login delegates to `claude auth login`. Bedrock,
Vertex and Foundry are not supported. A system keychain may defeat
directory isolation.

## Codex

Guise sets `CODEX_HOME` to `~/.codex-<profile>` for Codex CLI. Each
profile starts with its own settings, sessions and login. Guise clears
inherited OpenAI and Codex API keys, access token, base URL and account
overrides. It never copies the default login. You can link
`config.toml` to a trusted regular file to share settings. Provider
and credential-store settings in that file apply to every profile
using it. Guise rejects linked `auth.json` files and Codex homes.

`guise login work codex` runs `codex login`. For device authorization
use `guise exec work -- codex login --device-auth`. Status uses
`codex login status` without reading tokens or displaying raw output.
A successful local check does not prove token validity or isolation.
Codex controls credential storage. Its keyring, managed policy and
custom providers may behave differently from the default file store.

## Codex sharing

```bash
guise share
guise share personal codex instructions
guise share personal codex rules
guise unshare personal codex rules
guise unshare personal codex instructions
```

These commands link the profile's `AGENTS.md` and `rules/` to
`~/.codex/AGENTS.md` and `~/.codex/rules/`, respectively. Guise offers
to create missing sources in an interactive terminal. In scripts,
create the sources first. For manual setup, set `share_instructions`
or `share_rules` to true under `[profiles.personal.codex]` and run
`guise init`. Both settings default to false.

Restart Codex after changes. A profile's `AGENTS.override.md` takes
precedence over `AGENTS.md`. Shared rules can allow commands without
prompting. Changes to shared files, including approvals saved by
Codex, affect all profiles using them. Guise refuses to overwrite
local files, removes only links it created, and does not link
`auth.json` or change `config.toml` in the Codex directory.

## Share the Claude status line

To reuse the status line inside Claude Code, configure it in
`~/.claude/settings.json` first. Review the command before sharing:
Claude runs it with the selected profile's environment. Use a shared
script path such as `~/.claude/statusline.sh`. Do not put secrets
in the command.

```bash
guise share work claude statusline
guise doctor
```

Guise copies just the `statusLine` object into the profile's
`settings.json`. The command must have type `command`, a nonempty
`command` string and optionally a nonnegative integer `padding`.
The script itself stays in place. Script edits take effect the next
time Claude runs it. After changing the command or padding in the
default settings, run `guise init` to sync the new value.

Alternatively, set `share_statusline = true` under
`[profiles.work.claude]` and run `guise init`. If the profile already
links to the default settings, it already uses that status line.
Guise won't edit linked files or overwrite a custom status line.

Run `guise unshare work claude statusline` to stop syncing. Guise
removes its copy only if you haven't edited it. It preserves other
settings, though JSON formatting and key order may change.

## Share Claude instructions and rules

Run `guise share` to list sharing settings without changing them.
Enable or disable each resource independently. These commands update
the profile and apply the change immediately:

```bash
guise share work-1l claude instructions
guise share work-1l claude rules
guise unshare work-1l claude rules
guise unshare work-1l claude instructions
```

Alternatively, edit the profile in `~/.config/guise/config.toml` (or
the XDG equivalent). Both options default to false.

```toml
[profiles.work-1l.claude]
share_instructions = true
share_rules = true
```

Run `guise init` and start a new Claude session. Check `/memory` to
see which instructions loaded. Guise imports `@~/.claude/CLAUDE.md`
before your profile instructions and links the profile's `rules`
directory to `~/.claude/rules`. If the rules directory is missing,
`guise share work-1l claude rules` offers to create it. In scripts or
when using `guise init`, create it first. Guise never creates your
global `CLAUDE.md`. Only share
trusted instructions: changes apply to all profiles using them.
Guise does not copy credentials or share the whole Claude directory.

Guise refuses to replace a local rules directory or unrelated link.
Set either option to false and run `guise init` to remove the matching
Guise-managed import or link. Existing manual imports and links are
left alone. This configures sharing, not warning suppression.

## Optional adapters

These are example tables, not required defaults. Enable the adapter
in the profile's `tools` list first. If an older configuration uses
`profiles = { ... }`, `guise add` expands the edited profile so it can
accept nested sections. Run `guise init` after manual edits.
Paths under `~/.config` respect `XDG_CONFIG_HOME`.

```toml
[profiles.dev]
tools = ["github", "git", "aws", "vercel", "pi", "gemini", "kubectl"]

[profiles.dev.github]
host = "github.com"
account = "example-user"

[profiles.dev.git]
name = "Example User"
email = "dev@example.invalid"
# signing_key = "~/.ssh/dev.pub"
# ssh_identity = "~/.ssh/dev.pub"

[profiles.dev.aws]
profile = "development"
region = "us-east-1"
account = "111111111111"

[profiles.dev.vercel]
scope = "example-team"

[profiles.dev.pi]
provider = "openai-codex"

[profiles.dev.kubectl]
context = "development"
namespace = "example"
```

### GitHub CLI and Git

`guise login dev github` runs the native web login with
`GH_CONFIG_DIR=~/.config/gh-dev`. The optional host defaults to
github.com. Existing tokens in the environment are cleared. The OS
credential store can still be shared. Do not assume independent
logout or separate keychains. GitHub and AWS `account` values are
expectations checked by `guise status --verify`, not enforcement
or automatic account selection. A mismatch is displayed and sets
`account_mismatch` in JSON. Do not rely on exit code for enforcement.

### Git configuration

By default Git uses `GIT_CONFIG_GLOBAL=~/.config/git-dev/config`, not your
regular global Git config. Check any hooks, signing programs and
credential settings you need before committing. Configure both
`name` and `email` or use native Git settings in that profile.
The shim sets `user.useConfigOnly` and applies the configured identity.
`signing_key` enables SSH commit signing. `ssh_identity` selects an
identity with OpenSSH; the existing SSH agent is not replaced.
When GitHub is also enabled, the Git shim routes HTTPS credentials
for its host through `gh auth git-credential`. Git has no login
command. Check locally with `git var GIT_AUTHOR_IDENT`.

To use Git's normal global files for a trusted profile, set
`git.inherit_global = true` or run:

```bash
guise set personal git.inherit_global true
guise doctor
```

This clears `GIT_CONFIG_GLOBAL` instead of selecting the private file.
The private file stays on disk. Git loads your normal global aliases,
signing programs, conditional includes and credential helpers. Writes
with `git config --global` now change your normal settings. Explicit
Guise author and signing options still apply to shim commands.
Use `guise unset personal git.inherit_global` to restore isolation.

For selective sharing, keep isolation and add Git `[include]` entries
to the profile config for reviewed files only. Never include personal
credentials in a work profile.

`doctor` uses the system Git to inspect global author and signing
settings without displaying values. It does not test keys, run a
signer or check repository-specific overrides.

### AWS CLI

`guise login dev aws` runs `aws configure sso` for a new config and
`aws sso login` for an existing one. Use `default` or the profile
specified above. If your config already exists but lacks that profile,
run `guise exec dev -- aws configure sso --profile development`.
Use unique SSO session names per identity.

Config, credentials and login state live under `~/.aws-dev`.
The CLI gets its own `HOME` at `~/.aws-dev/cli-home` for SSO and role
caches. Use absolute paths for external helpers. Guise clears static
credentials and container overrides and disables EC2 metadata access.
Other SDKs retain the shell's HOME, so they may not see the CLI's
SSO cache and may find other credentials. Verification uses AWS STS.

### Vercel

`guise login dev vercel` uses native login. The shims supply
`--global-config ~/.config/vercel-dev` and optionally `--scope`
outside login/logout. Guise clears inherited project and team
IDs and tokens. A checkout's local project link still matters.
Verification runs `vercel whoami`, not a deployment or team check.

### Kubernetes

Populate `~/.kube-dev/config` using your cluster provider. There is
no universal kubectl login. Guise sets `KUBECONFIG` and the shim adds
a private cache directory and optional context and namespace flags.
Use `kubectl config get-contexts` to inspect local contexts. Only use
trusted kubeconfigs: `guise status --verify` runs `kubectl auth whoami`
and may invoke credential plugins. Other clients may ignore these CLI
flags. A namespace is not an access control boundary.

### Pi and Gemini CLI

`guise login dev pi` runs `pi auth login <provider>` when a provider
is configured. Otherwise, use `/login` in the interactive launch.
Pi stores agent resources under `~/.pi-dev`. Verification checks
provider readiness using `pi auth check --no-refresh`, not a model
request. Provider selection in Pi is independent of this check.

`guise login dev gemini` opens Gemini CLI. Use its native login flow.
Guise sets `GEMINI_CLI_HOME=~/.gemini-dev`; Gemini adds `.gemini`.
Guise requests file-backed storage with `GEMINI_FORCE_FILE_STORAGE`
instead of a shared native keychain. Protect the resulting directory.
Project settings, dotenv files and provider-specific discovery can
still override authentication in either agent.

### Shared resources

Run `guise share` for configured sharing flags. For example:

```bash
guise share dev pi themes
guise share dev gemini instructions
guise unshare dev pi themes
```

- Claude: instructions, rules, skills, plugins, settings, statusline.
- Codex: instructions, rules, skills, config.
- Pi: instructions, skills, extensions, themes, settings.
- Gemini: instructions, settings, skills, extensions.

Links use the corresponding default tool home, including
`~/.pi/agent` for Pi. Shared settings use `settings.json`; Codex
config uses `config.toml`. Only link trusted, non-secret resources.
Guise rejects known credential files and common sensitive settings
fields during provisioning. It cannot detect arbitrary secrets in
files or protect against later edits. Extensions, plugins and hooks
can execute code. Do not share them across trust boundaries.

## Add an adapter

Implement `Adapter` in `src/adapters.rs` and register it in `TOOLS`.
Declare executable names, settings, managed variables, directory,
environment plan, diagnostics and native login arguments. Override
provisioning if needed. Keep it idempotent. Add integration tests with
temporary homes, conflicting inherited variables and mock executables.
Never print credentials in test output or diagnostics.

## Live release checks

Use dedicated test accounts on both macOS and Linux. Keep account
identifiers, tokens and credential files out of logs. Record tool and
OS versions and pass/fail only. Do not run these checks in public CI.

1. Create two test profiles with the tools to check. Use different
   test accounts through each tool. Use `claude auth status` and
   `gcloud auth list` interactively to verify each identity.
2. Switch repeatedly in one shell and run both profiles concurrently
   in separate shells. Restart shells and repeat. Log out of one
   Claude profile with `claude auth logout` and recheck the other.
   Verify macOS keychain separation. In Codex, check `/status` in both
   sessions. Run `codex logout` in one test profile and verify the
   other remains signed in. If the other identity changes, report that
   version as unsupported.
3. Check gcloud account, project and native configuration selection.
   Verify separate credential databases. Log in to ADC separately
   for each profile. Test actual SDK identity with and without a local
   ADC file, including a machine with default ADC. Record fallback by
   SDK and version. Do not infer isolation from file paths.
4. Test each shell with mise activation, directory-specific versions,
   `mise run` tasks, nested shells and PATH updates. Check
   `guise which claude`, `guise which gcloud` and `guise doctor`.
   Compare direct and shimmed invocations before accepting a release.
