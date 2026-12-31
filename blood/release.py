"""Build the Blood release from the same Cargo version as the Rust reference."""

import filecmp
import json
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "blood"
BINARY = ROOT / "target/guise-blood"


def build() -> None:
    metadata = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"],
        cwd=ROOT,
    )
    (version,) = [
        p["version"] for p in json.loads(metadata)["packages"] if p["name"] == "guise"
    ]
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError("Expected a stable Guise release version")

    # Release Please owns Cargo.toml. Stamp only the temporary build tree so
    # candidate checks, tagged builds and local previews never edit the checkout.
    BINARY.parent.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        for path in SOURCE.glob("*.blood"):
            shutil.copyfile(path, work / path.name)
        manifest = work / "package.blood"
        package = manifest.read_text()
        (preview,) = re.findall(r'version: "(\d+\.\d+\.\d+)"', package)
        manifest.write_text(
            package.replace(f'version: "{preview}"', f'version: "{version}"')
        )
        main = work / "main.blood"
        banner = f"guise {version} (Blood)"
        main.write_text(
            main.read_text().replace(f"guise {preview} (Blood preview)", banner)
        )
        lock = SOURCE / "package.lock"
        shutil.copyfile(lock, work / lock.name)
        subprocess.run(["blood", "pkg", "fetch"], cwd=work, check=True)
        if not filecmp.cmp(lock, work / lock.name, shallow=False):
            raise ValueError("Blood dependency fetch changed package.lock")
        for args in (
            ["check"],
            ["lint"],
            ["test", "--engine", "native"],
            ["build", "--release", "-o", str(BINARY)],
        ):
            subprocess.run(["blood", "--frozen", *args], cwd=work, check=True)
        if subprocess.check_output([BINARY, "--version"], text=True).strip() != banner:
            raise ValueError("Blood release version does not match Cargo.toml")


if __name__ == "__main__":
    build()
