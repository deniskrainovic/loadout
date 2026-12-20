"""Collect the locked native build's upstream notices without a network request."""
import json
import platform
import subprocess
from collections import defaultdict
from pathlib import Path

arch = {"arm64": "aarch64", "x86_64": "x86_64"}[platform.machine()]
metadata = json.loads(subprocess.check_output([
    "cargo", "metadata", "--locked", "--offline", "--format-version", "1",
    "--filter-platform", f"{arch}-apple-darwin",
]))
licenses = defaultdict(list)


def add(path, label):
    content = path.read_text(encoding="utf-8").strip()
    if label not in licenses[content]:
        licenses[content].append(label)


for package in metadata["packages"]:
    if package["id"] == metadata["resolve"]["root"]:
        continue
    root = Path(package["manifest_path"]).parent
    name = package["name"]
    source = package["source"]
    if "github.com/anomalyco/rune" in source:
        if name == "rune":
            repo = root.parents[1]
            add(repo / "LICENSE", "Rune and its workspace crates — " + source.split("#")[-1])
            add(repo / "THIRD_PARTY_NOTICES.md", "Rune upstream notices")
            for font in sorted((root / "assets").glob("*-LICENSE.txt")):
                add(font, "Rune assets — " + font.name)
        continue
    version = package["version"]
    label = f"{name} {version} — https://crates.io/crates/{name}/{version}"
    # Pick a license shipped with the crate. Prefer MIT when dual-licensed.
    for candidate in ("LICENSE-MIT", "LICENSE-MIT.md", "LICENSE-MIT0", "LICENSE",
                      "LICENSE.txt", "LICENSE_A2", "LICENSE-APACHE"):
        if (root / candidate).is_file():
            add(root / candidate, label)
            break
    else:
        raise RuntimeError(f"No bundled license found for {name} {version}")
    for extra in ("LICENSE-UNICODE", "NOTICE", "NOTICE.txt", "LICENSE.BSD-2-Clause", "LICENSE.BSD-3-Clause"):
        if (root / extra).is_file():
            add(root / extra, label)

print("Loadout • Third-party notices")
for license_text, labels in licenses.items():
    print("\n" + "=" * 72 + "\n")
    print("\n".join(labels))
    print("\n" + license_text)
