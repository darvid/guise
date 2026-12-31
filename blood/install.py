"""Switch the Fish-preferred Guise executable, never the mise installation."""

import argparse
import fcntl
import filecmp
import os
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

BUILD = Path(__file__).resolve().parents[1] / "target/guise-blood"


def version(binary: Path) -> str:
    if binary.is_symlink() or not binary.is_file() or not os.access(binary, os.X_OK):
        raise ValueError(f"Expected a regular executable at {binary}")
    result = subprocess.run(
        [binary, "--version"], check=True, capture_output=True, text=True, timeout=5
    )
    return result.stdout.strip()


def is_blood(banner: str) -> bool:
    return bool(re.fullmatch(r"guise \d+\.\d+\.\d+ \(Blood(?: preview)?\)", banner))


def switch(action: str, binary: Path, backup: Path) -> None:
    current = version(binary)
    blood = is_blood(current)
    if action == "install":
        if not blood and not re.fullmatch(r"guise \d+\.\d+\.\d+", current):
            raise ValueError(f"Not a Guise release: {binary}")
        if not is_blood(version(BUILD)):
            raise ValueError(f"Not a Blood build: {BUILD}")
        if not blood and os.path.lexists(backup):
            raise ValueError(f"Refusing to overwrite an existing backup: {backup}")
        source = BUILD
    else:
        if not blood:
            raise ValueError(f"Blood is not installed at {binary}")
        source = backup
    if blood and not re.fullmatch(r"guise \d+\.\d+\.\d+", version(backup)):
        raise ValueError(f"Invalid Rust backup: {backup}")

    # Keep the path stable: both implementations resolve their own path when
    # refreshing shims. Never run reshim from the staging or backup location.
    with tempfile.TemporaryDirectory(dir=binary.parent) as tmp:
        staged = Path(tmp) / "guise"
        previous = Path(tmp) / "previous"
        shutil.copy2(source, staged)
        new_version = version(staged)
        os.link(binary, previous)
        if not blood:
            os.link(binary, backup)
        try:
            if not filecmp.cmp(binary, staged, shallow=False):
                os.replace(staged, binary)
            subprocess.run([binary, "reshim"], check=True)
        except BaseException:
            os.replace(previous, binary)
            if not blood:
                backup.unlink()
            raise
        if action == "restore":
            backup.unlink()
    print(f"Installed {new_version} at {binary}")
    print("Reload Fish: ~/.local/opt/guise/bin/guise activate fish | source")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("install", "restore"))
    args = parser.parse_args()
    root = Path.home() / ".local/opt/guise"
    try:
        if root.is_symlink() or (root / "bin").is_symlink():
            raise ValueError(f"Refusing a linked install directory under {root}")
        if not (root / "bin/guise").is_file():
            raise ValueError("No local Guise binary. Run mise run install:local first.")
        with (root / ".blood-switch.lock").open("a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            switch(args.action, root / "bin/guise", root / "guise.rust-backup")
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        parser.exit(1, f"Error: {error}\n")


if __name__ == "__main__":
    main()
