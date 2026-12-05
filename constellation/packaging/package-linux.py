"""Build and bundle the locked Linux x86_64 desktop release. Run from constellation/."""
import gzip
import hashlib
import io
import json
from pathlib import Path
import platform
import re
import subprocess
import tarfile
import tomllib

root = Path(__file__).resolve().parents[1]
if platform.system() != "Linux" or platform.machine() != "x86_64":
    raise SystemExit("This package recipe targets Linux x86_64.")
subprocess.run(["cargo", "build", "--release", "--workspace", "--locked"], cwd=root, check=True)
version = tomllib.loads((root / "Cargo.toml").read_text())["workspace"]["package"]["version"]
stem = f"constellation-{version}-linux-x86_64"
dest = root / "dist"
dest.mkdir(exist_ok=True)
archive = dest / f"{stem}.tar.gz"

def cargo(*args):
    return subprocess.check_output(["cargo", *args], cwd=root, text=True)

metadata = json.loads(cargo("metadata", "--locked", "--format-version", "1",
                            "--filter-platform", "x86_64-unknown-linux-gnu"))
tree = cargo("tree", "--locked", "-p", "constellation-desktop", "-e", "normal,build",
             "--prefix", "none", "--format", "{p}")
active = set(re.findall(r"^([\w-]+) v(\S+)", tree, re.MULTILINE))
entries = {"constellation": root / "target/release/constellation", "LICENSE": root / "LICENSE"}
for directory in ("docs", "fixtures", "packaging"):
    for file in sorted((root / directory).rglob("*")):
        if file.is_file() and file.name != Path(__file__).name:
            entries[str(file.relative_to(root))] = file

for pkg in metadata["packages"]:
    base = Path(pkg["manifest_path"]).parent
    if (pkg["name"], pkg["version"]) not in active:
        continue
    if pkg["source"] is None and not base.is_relative_to(root / "vendor"):
        continue
    for path in sorted(base.iterdir()):
        if path.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT")):
            files = [path] if path.is_file() else sorted(p for p in path.rglob("*") if p.is_file())
            for file in files:
                entries[f"licenses/{pkg['name']}-{pkg['version']}/{file.relative_to(base)}"] = file

with archive.open("wb") as disk, gzip.GzipFile(filename="", fileobj=disk, mode="wb", mtime=0) as compressed:
    with tarfile.open(fileobj=compressed, mode="w") as tar:
        for name, file in sorted(entries.items()):
            data = file.read_bytes()
            info = tarfile.TarInfo(f"{stem}/{name}")
            info.size = len(data)
            info.mode = 0o755 if name == "constellation" else 0o644
            tar.addfile(info, io.BytesIO(data))

digest = hashlib.sha256(archive.read_bytes()).hexdigest()
(dest / "SHA256SUMS").write_text(f"{digest}  {archive.name}\n")
print(f"{archive.name}  {digest}")
