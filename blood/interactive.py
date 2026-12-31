"""Exercise the Blood CLI's interactive paths in a disposable terminal."""

import json
import os
import pty
import re
import select
import subprocess
import tempfile
import termios
from pathlib import Path

BINARY = Path(__file__).resolve().parents[1] / "target/guise-blood"


def interact(home, args, question, reply, *, success=True):
    master, slave = pty.openpty()
    try:
        before = termios.tcgetattr(slave)
        with subprocess.Popen(
            [BINARY, *args],
            stdin=slave,
            stderr=slave,
            stdout=subprocess.PIPE,
            env={"HOME": str(home), "PATH": "/usr/bin:/bin", "TERM": "dumb"},
            cwd=home,
        ) as child:
            try:
                transcript = b""
                while question not in transcript:
                    if not select.select([master], [], [], 5)[0]:
                        raise TimeoutError(f"no prompt for {args}")
                    transcript += os.read(master, 4096)
                assert not termios.tcgetattr(slave)[3] & termios.ECHO
                os.write(master, reply)
                output, _ = child.communicate(timeout=5)
                while select.select([master], [], [], 0)[0]:
                    transcript += os.read(master, 4096)
                assert termios.tcgetattr(slave) == before
                assert (child.returncode == 0) == success, args
                assert b"private-fixture" not in output + transcript
                return output
            finally:
                if child.poll() is None:
                    child.kill()
    finally:
        os.close(master)
        os.close(slave)


def check_colors(home, env):
    env = dict(env, TERM="xterm-256color", GUISE_SESSION_OVERRIDE="work")

    def terminal(*args, **overrides):
        master, slave = pty.openpty()
        try:
            subprocess.run(
                [BINARY, *args],
                cwd=home,
                env=env | overrides,
                stdout=slave,
                stderr=subprocess.PIPE,
                check=True,
                timeout=5,
            )
            data = b""
            while select.select([master], [], [], 0)[0]:
                data += os.read(master, 4096)
            return data.replace(b"\r\n", b"\n")
        finally:
            os.close(master)
            os.close(slave)

    for args in [("status",), ("doctor",), ("list",), ("show", "work"), ("share",)]:
        plain = subprocess.check_output(
            [BINARY, *args], cwd=home, env=env, stderr=subprocess.PIPE
        )
        colored = terminal(*args)
        assert b"\x1b[" in colored and b"\x1b[" not in plain, args
        assert re.sub(rb"\x1b\[[0-9;]+m", b"", colored) == plain, args
        assert terminal(*args, NO_COLOR="") == plain, args
        assert terminal(*args, TERM="dumb") == plain, args
    for cmd in ["status", "doctor", "list"]:
        data = terminal(cmd, "--json")
        assert b"\x1b" not in data
        json.loads(data)


def check(home):
    env = {"HOME": str(home), "PATH": "/usr/bin:/bin"}
    for args in (["init"], ["create", "work", "--tools", "gh,claude"]):
        subprocess.run(
            [BINARY, *args], check=True, cwd=home, env=env, capture_output=True
        )
    check_colors(home, env)
    cfg = home / ".config/guise/config.toml"
    prompt = ["set", "work", "gh.account", "--prompt"]
    before = cfg.read_bytes()
    interact(home, prompt, b"Expected", b"\x03", success=False)
    assert cfg.read_bytes() == before
    interact(home, prompt, b"Expected", b"private-fixture\r")
    assert b"private-fixture" in cfg.read_bytes()
    assert cfg.stat().st_mode & 0o777 == 0o600
    out = interact(home, ["__hook", "bash", "switch"], b"Profile number:", b"1\r")
    assert b"GUISE_SESSION_OVERRIDE='work'" in out
    interact(home, ["share", "work", "claude", "rules"], b"Create ", b"y\r")
    assert (home / ".claude-work/rules").is_symlink()
    delete = ["delete", "work", "--purge"]
    before = cfg.read_bytes()
    interact(home, delete, b"Permanently delete", b"n\r", success=False)
    assert cfg.read_bytes() == before
    assert (home / ".claude-work").is_dir()
    interact(home, delete, b"Permanently delete", b"y\r")
    assert not (home / ".claude-work").exists()
    assert (home / ".claude/rules").is_dir()
    print("Interactive account, switch, share and purge checks passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        check(Path(directory).resolve())
