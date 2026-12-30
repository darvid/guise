"""Run the same disposable CLI scenarios against Rust and Blood."""

import hashlib
import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RUST = ROOT / "target/release/guise"
BLOOD = ROOT / "target/guise-blood"
CONFIG = """
schema_version = 1
default = "personal"
[settings]
resolver = "auto"
[profiles.personal]
tools = ["codex"]
[profiles.work]
storage_id = "studio"
tools = ["claude", "codex", "github", "git", "gcloud", "aws", "vercel", "pi", "gemini", "kubectl"]
default_environment = "dev"
env = { TEAM = "example" }
[profiles.work.github]
account = "sample-account"
[profiles.work.git]
name = "Sample User"
email = "sample@example.invalid"
[profiles.work.environments.dev]
[profiles.work.environments.dev.kubectl]
context = "dev"
namespace = "engineering"
[profiles.work.environments.prod]
tools = ["aws"]
explicit_only = true
env = { TEAM = "sensitive-value" }
[profiles.work.environments.prod.aws]
account = "111111111111"
[bindings]
"~/src" = "personal"
"~/src/app" = "work"
"""


def check(home):
    cwd = home / "src/app/subdir"
    cwd.mkdir(parents=True)
    config = home / ".config/guise/config.toml"
    config.parent.mkdir(parents=True)
    config.write_text(CONFIG)
    tools = home / "bin"
    tools.mkdir()
    env = {"HOME": str(home), "PATH": str(tools), "TERM": "dumb", "GH_TOKEN": "mock"}
    count = 0

    def compare(*args, success=True):
        nonlocal count
        results = []
        for binary in (RUST, BLOOD):
            run = subprocess.run(
                [binary, *args],
                env=env,
                cwd=cwd,
                capture_output=True,
                timeout=5,
                text=True,
                check=False,
            )
            assert (run.returncode == 0) == success, (binary, args, run.stderr)
            assert "sensitive-value" not in run.stdout
            assert "sample-account" not in run.stdout
            output = run.stdout
            if "--json" in args and args[0] != "exec" and output:
                output = json.loads(output)
            results.append((run.returncode, output))
        assert results[0] == results[1], (args, results)
        count += 1

    for tool in (
        "gh",
        "git",
        "aws",
        "kubectl",
        "vc",
        "claude",
        "codex",
        "pi",
        "gemini",
        "gcloud",
        "vercel",
    ):
        file = tools / tool
        file.write_text(
            "#!/bin/sh\n"
            'test -z "$GH_TOKEN" || exit 40\n'
            'printf "%s\\n" "$GUISE_ACTIVE_TARGET" "$HOME" "$GH_CONFIG_DIR" '
            '"$AWS_CONFIG_FILE" "$CLOUDSDK_CONFIG" "$CODEX_HOME" '
            '"$PI_CODING_AGENT_DIR" "$GEMINI_CLI_HOME" "$CLAUDE_CONFIG_DIR" '
            '"$KUBECONFIG" "$GIT_CONFIG_GLOBAL" "$@"\n'
        )
        file.chmod(0o700)
        compare("exec", "work", "--", tool, "example", "--json", "title")
    compare("exec", "work:prod", "--", "aws", "example")
    compare("exec", "personal", "--", "gh", "example", success=False)
    compare("exec", "work", "--", "kubectl", "-nother", success=False)
    compare("exec", "work", "--", "vc", "--token=example", success=False)
    compare("which", "github")
    compare("status", "work:dev", "--json")
    compare("status", "work:prod", "--verify", "--json")
    compare("verify", "work", "git", "--json", success=False)
    compare("verify", "work", "claude", "--json", success=False)
    for command in (
        "use :",
        "set work:dev gcloud.",
        "share work:dev ",
        "environment create w",
        "set work default_environment ",
    ):
        compare("__complete", "--", *command.split(" "))
    mise = tools / "mise"
    mise.write_text(
        "#!/bin/sh\n"
        'test "$MISE_OFFLINE:$MISE_AUTO_INSTALL:$MISE_UPGRADE_AUTO_PRUNE:'
        '$MISE_LOCKFILE_AUTO_PRUNE" = "1:0:0:0" || exit 1\n'
        'echo "$HOME/bin/vc"\n'
    )
    mise.chmod(0o700)
    compare("which", "gh")
    mise.unlink()
    for command in (
        "list",
        "list --json",
        "bindings",
        "environment list",
        "current --json",
        "show :dev --json",
        "show work:prod",
        "diff :prod",
        "diff :prod --json",
        "env",
    ):
        compare(*command.split())
    for shell, flags in (
        ("bash", ["--noprofile", "--norc"]),
        ("zsh", ["-f"]),
        ("fish", ["--no-config"]),
    ):
        executable = shutil.which(shell)
        if not executable:
            raise RuntimeError(f"{shell} is required for shell parity tests")
        if shell == "fish":
            script = """
                "$BINARY" activate fish | source; or exit 1
                test "$GUISE_ACTIVE_TARGET" = work:dev; or exit 2
                not set -q GH_TOKEN; or exit 3
                guise use :prod; or exit 4
                test "$GUISE_ACTIVE_TARGET" = work:prod; or exit 5
                guise off; or exit 6
                test "$GH_TOKEN" = mock; or exit 7
                guise auto; or exit 8
                cd "$HOME"; or exit 9
                test "$GUISE_ACTIVE_TARGET" = personal
            """
        else:
            script = """
                eval "$("$BINARY" activate "$TEST_SHELL")" || exit 1
                test "$GUISE_ACTIVE_TARGET" = work:dev || exit 2
                test -z "${GH_TOKEN+x}" || exit 3
                guise use :prod || exit 4
                test "$GUISE_ACTIVE_TARGET" = work:prod || exit 5
                guise off || exit 6
                test "$GH_TOKEN" = mock || exit 7
                guise auto || exit 8
                cd "$HOME" || exit 9
                test "$GUISE_ACTIVE_TARGET" = personal
            """
        for binary in (RUST, BLOOD):
            subprocess.run(
                [executable, *flags, "-c", script],
                cwd=cwd,
                check=True,
                env={
                    **env,
                    "BINARY": str(binary),
                    "TEST_SHELL": shell,
                    "PATH": f"{tools}:/usr/bin:/bin",
                },
                timeout=10,
            )
        count += 1

    shims = home / ".local/share/guise/shims"
    shims.mkdir(parents=True)
    for tool in ("gh", "kubectl", "vc"):
        shim = shims / tool
        outputs = []
        for binary in (RUST, BLOOD):
            shim.symlink_to(binary)
            output = subprocess.check_output(
                [shim, "example", "--json", "title"],
                cwd=cwd,
                env={**env, "PATH": f"{shims}:{tools}"},
                timeout=5,
                text=True,
            )
            shim.unlink()
            outputs.append(output)
        assert outputs[0] == outputs[1] and "--json" in outputs[1]
        count += 1

    project = cwd.parent / "guise.toml"
    project.write_text('profile = "personal"\n')
    compare("current", success=False)
    trust = home / ".local/state/guise/trust.toml"
    trust.parent.mkdir(parents=True)
    digest = hashlib.sha256(project.read_bytes()).hexdigest()
    trust.write_text(f'"{project}" = "{digest}"\n')
    compare("current", "--json")
    project.write_text('profile = "work"\n')
    compare("current", success=False)
    env["GUISE_SESSION_OVERRIDE"] = "work:"
    compare("current", "--json")
    env["GUISE_SESSION_DISABLED"] = "1"
    compare("current", "--json")
    project.unlink()
    auth = home / ".codex-studio/auth.json"
    auth.parent.mkdir()
    auth.symlink_to(config)
    compare("show", "work", "--json", success=False)
    auth.unlink()
    os.link(config, auth)
    compare("list", success=False)
    auth.unlink()
    adc = home / ".config/gcloud/application_default_credentials.json"
    adc.parent.mkdir()
    adc.write_text("{}")
    compare("exec", "work", "--", "gh", "example", success=False)
    compare("exec", "work", "--", "gcloud", "auth", "login", "--extra", success=False)
    print(f"{count} Rust/Blood CLI comparisons passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        check(Path(directory).resolve())
