"""Collect redistribution notices for the dependencies of the shipped dylib."""
import json
from pathlib import Path
import subprocess
import sys

root = Path(__file__).resolve().parents[1]
licenses = root / "platforms/macos/Licenses"
target = "aarch64-apple-darwin"
features = ["--features", "slime-ffi/neural"] if sys.argv[1] == "true" else []


def cargo(*args):
    return subprocess.check_output(
        ["cargo", *args, "--locked", "--offline", *features], cwd=root, text=True
    )


metadata = json.loads(cargo("metadata", "--format-version=1", "--filter-platform", target))
packages = {(p["name"], p["version"]): p for p in metadata["packages"]}
tree = cargo("tree", "-p", "slime-ffi", "--target", target, "--edges", "normal",
             "--prefix", "none", "--format", "{p}")
for name, ver in sorted({tuple(line.split()[:2]) for line in tree.splitlines()}):
    package = packages[name, ver.removeprefix("v")]
    if not package["source"]:
        continue
    directory = Path(package["manifest_path"]).parent
    files = [directory / f for f in ("LICENSE-MIT", "LICENSE-UNICODE", "LICENSE-WHATWG")
             if (directory / f).is_file()]
    if name in ("llama-cpp-2", "llama-cpp-sys-2"):
        # The crates omit these files. Match the wrapper and its submodule
        # when updating llama-cpp-rs (7f0a0d95) and llama.cpp (9e3b928f).
        if ver != "v0.1.151":
            raise ValueError("Review the bundled llama licenses for " + ver)
        files = [licenses / "llama-cpp-rs.txt"]
        if name == "llama-cpp-sys-2":
            files.append(licenses / "llama.cpp.txt")
    print(name, ver, package["repository"] or "")
    for path in files or [directory / "LICENSE"]:
        print(path.read_text().strip(), end="\n\n")
