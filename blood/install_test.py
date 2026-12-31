"""Exercise the binary switch with real builds and disposable Guise paths."""

import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RUST = ROOT / "target/release/guise"
BLOOD = ROOT / "target/guise-blood"
INSTALLER = ROOT / "blood/install.py"


def check(home: Path) -> None:
    def run(*args, success=True):
        result = subprocess.run(
            args,
            cwd=home,
            env={"HOME": str(home), "PATH": "/usr/bin:/bin", "TERM": "dumb"},
            capture_output=True,
            check=False,
            timeout=15,
        )
        assert (result.returncode == 0) == success, result
        return result.stdout

    root = home / ".local/opt/guise"
    local = root / "bin/guise"
    backup = root / "guise.rust-backup"
    install = (sys.executable, INSTALLER, "install")
    restore = (sys.executable, INSTALLER, "restore")
    run(*install, success=False)
    local.parent.mkdir(parents=True)
    shutil.copy2(RUST, local)
    run(local, "init")
    run(local, "create", "demo", "--tools", "claude,gh")
    config = home / ".config/guise/config.toml"
    original = config.read_bytes()
    shim = home / ".local/share/guise/shims/gh"
    shim.unlink()
    shim.write_text("unmanaged")
    run(*install, success=False)
    assert local.read_bytes() == RUST.read_bytes()
    assert not backup.exists() and shim.read_text() == "unmanaged"
    shim.unlink()
    for _ in range(2):
        run(*install)
        assert local.read_bytes() == BLOOD.read_bytes()
        assert backup.read_bytes() == RUST.read_bytes()
        assert shim.resolve(strict=True) == local
    config.write_text("invalid = [")
    run(*restore, success=False)
    assert local.read_bytes() == BLOOD.read_bytes()
    assert backup.read_bytes() == RUST.read_bytes()
    config.write_bytes(original)
    shim.unlink()
    run(*restore)
    assert local.read_bytes() == RUST.read_bytes()
    assert shim.resolve(strict=True) == local
    assert not backup.exists()
    assert config.read_bytes() == original
    run(*restore, success=False)
    # A mise upgrade changes the executable path even if the old release
    # is already gone. An unrelated link must block the entire refresh.
    release = home / "installs/new/guise"
    release.parent.mkdir(parents=True)
    shutil.copy2(BLOOD, release)
    claude = shim.parent / "claude"
    shim.unlink()
    shim.symlink_to(home / "other-tool")
    run(release, "reshim", success=False)
    assert claude.resolve(strict=True) == local
    assert shim.readlink() == home / "other-tool"
    shim.unlink()
    shim.symlink_to(home / "installs/old/guise")
    run(release, "reshim")
    run(release, "reshim")
    assert all(link.resolve(strict=True) == release for link in shim.parent.iterdir())
    run(local, "reshim")
    assert all(link.resolve(strict=True) == local for link in shim.parent.iterdir())
    assert config.read_bytes() == original
    print("Blood install, reinstall, restore, rollback and shim upgrades passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(tmp).resolve())
