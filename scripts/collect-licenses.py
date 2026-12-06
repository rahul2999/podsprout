#!/usr/bin/env python3
"""Build-time only: collect dependency notices without exposing build paths."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess

parser = argparse.ArgumentParser()
parser.add_argument("--output", type=Path, required=True)
parser.add_argument("--target", help="Rust target triple; defaults to rustc host")
args = parser.parse_args()
target = args.target or next(line.split(": ", 1)[1] for line in subprocess.check_output(["rustc", "-vV"], text=True).splitlines() if line.startswith("host: "))
metadata = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--offline", "--filter-platform", target, "--format-version", "1"]))
nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
selected = set()
pending = [metadata["resolve"]["root"]]
while pending:
    identity = pending.pop()
    if identity in selected:
        continue
    selected.add(identity)
    for dependency in nodes[identity]["deps"]:
        if any(kind["kind"] != "dev" for kind in dependency["dep_kinds"]):
            pending.append(dependency["pkg"])
args.output.mkdir(parents=True, exist_ok=True)
index = []
for package in sorted(metadata["packages"], key=lambda item: (item["name"], item["version"])):
    if package["source"] is None or package["id"] not in selected:
        continue
    source = Path(package["manifest_path"]).parent
    files = [p for p in source.iterdir() if p.is_file() and p.name.lower().startswith(("license", "copying", "notice"))]
    if package.get("license_file"):
        files.append(source / package["license_file"])
    for directory in (source / "LICENSES", source / "licenses"):
        if directory.is_dir():
            files.extend(p for p in directory.rglob("*") if p.is_file())
    files = sorted(set(files))
    if not files:
        fallback = Path(__file__).resolve().parent.parent / "third-party" / f"{package['name']}-{package['version']}"
        if fallback.is_dir():
            files = sorted(p for p in fallback.iterdir() if p.is_file() and p.name.startswith("LICENSE"))
    if not files:
        raise SystemExit(f"No license text found for {package['name']} {package['version']}; inspect before release")
    destination = args.output / f"{package['name']}-{package['version']}"
    destination.mkdir(parents=True, exist_ok=True)
    for number, path in enumerate(files):
        shutil.copyfile(path, destination / f"{number}-{path.name}")
    index.append({key: package.get(key) for key in ("name", "version", "license", "repository")})
(args.output / "index.json").write_text(json.dumps(index, indent=2) + "\n")
print(f"Collected notices for {len(index)} dependencies; no build paths included")
