#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-or-later
"""Build a relocatable headless Temblor multiplayer server for the current host."""
import json
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile

from package_notices import ROOT, output, include_notices

target = next(line.split()[1] for line in output("rustc", "-vV").splitlines() if line.startswith("host:"))
subprocess.run(["cargo", "build", "--release", "--locked", "-p", "temblor-server"], cwd=ROOT, check=True)
meta = json.loads(output("cargo", "metadata", "--locked", "--filter-platform", target, "--format-version", "1"))
build = Path(meta["target_directory"])
name = f"temblor-server-{target}"
archive = build / "dist" / (name + ".tar.gz")
archive.parent.mkdir(exist_ok=True)
with tempfile.TemporaryDirectory(dir=archive.parent) as tmp:
    bundle = Path(tmp) / name
    shutil.copytree(ROOT / "release", bundle / "release", ignore=shutil.ignore_patterns(".DS_Store"))
    shutil.copy2(build / "release/temblor-server", bundle)
    shutil.copy2(ROOT / "README.md", bundle)
    include_notices(bundle / "licenses", meta["packages"], target, "temblor-server")
    staged = Path(tmp) / archive.name
    with tarfile.open(staged, "w:gz") as tar:
        tar.add(bundle, arcname=name)
    staged.replace(archive)
print(archive)
