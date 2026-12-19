"""Local end-to-end release timings. No network or user profiles."""

import statistics
import subprocess
import tempfile
import time
from pathlib import Path

binary = Path(__file__).resolve().parents[1] / "target/release/guise"


def measure(label, *args):
    samples = []
    for _ in range(40):
        start = time.perf_counter_ns()
        run(*args)
        samples.append((time.perf_counter_ns() - start) / 1e6)
    print(f"{label}: median {statistics.median(samples):.2f} ms")


with tempfile.TemporaryDirectory() as root:
    home = Path(root)
    env = {"HOME": root, "PATH": f"{root}:/usr/bin:/bin"}

    def run(*args):
        subprocess.run(args, env=env, cwd=home, check=True,
                       stdout=subprocess.DEVNULL)

    (home / "claude").symlink_to("/usr/bin/true" if Path("/usr/bin/true").exists() else "/bin/true")
    run(binary, "init")
    run(binary, "create", "work", "--tools", "claude,gcloud")
    run(binary, "bind", "work")
    measure("CLI startup", binary, "--version")
    measure("resolution + startup", binary, "current")
    measure("environment + resolution + startup", binary, "env")
    measure("shim + true", home / ".local/share/guise/shims/claude")
    measure("100 unchanged hooks + Bash activation", "bash", "-c",
            'eval "$("$1" activate bash)"; for ((i=0;i<100;i++)); do _guise_refresh; done',
            "bash", binary)
