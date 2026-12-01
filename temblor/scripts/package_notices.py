# SPDX-License-Identifier: GPL-2.0-or-later
import json
import shutil
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def output(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True)


def include_notices(destination, packages, target, binary):
    tree = output("cargo", "tree", "--locked", "-p", binary, "--target",
                  target, "-e", "normal", "--prefix", "none", "--format", "{p}")
    linked = {tuple(line.split()[:2]) for line in tree.splitlines()}
    inventory = []
    for package in packages:
        name, version = package["name"], package["version"]
        if not package["source"] or (name, "v" + version) not in linked:
            continue
        source = Path(package["manifest_path"]).parent
        dest = destination / "crates" / f"{name}-{version}"
        notices = [p for p in source.iterdir()
                   if p.name.lower().startswith(("license", "licence", "copying", "copyright", "notice"))]
        if package["license_file"]:
            notices.append(source / package["license_file"])
        if name == "epaint_default_fonts":
            notices.extend((source / "fonts").glob("*.txt"))
        for path in notices:
            to = dest / path.relative_to(source)
            to.parent.mkdir(parents=True, exist_ok=True)
            if path.is_dir():
                shutil.copytree(path, to, dirs_exist_ok=True)
            else:
                shutil.copyfile(path, to)
        inventory.append({"name": name, "version": version, "license": package["license"],
                          "source": f"https://static.crates.io/crates/{name}/{name}-{version}.crate"})
    (destination / "dependencies.json").write_text(json.dumps(inventory, indent=2) + "\n")
