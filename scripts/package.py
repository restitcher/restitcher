#!/usr/bin/env python3
"""Pack the app and the programs for one system into a download, with the licenses of everything built in.

  python3 scripts/package.py NAME FOLDER_WITH_PROGRAMS   ->  dist/restitcher-VERSION-NAME.zip or .tar.gz

It then unpacks the result somewhere else and runs it, so a download that can't start is never published.
"""
import json
import plistlib
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PROGRAMS = ["restitcher", "restitcher-app", "restitcher-plugin-inkstitch", "restitcher-plugin-zigzag", "restitcher-plugin-vemb"]


def run(*command, **more):
    return subprocess.run([str(c) for c in command], check=True, capture_output=True, encoding="utf-8", **more).stdout


def licenses(packages):
    """The license texts of all libraries; their terms ask for a copy with every program."""
    out = ["Restitcher is built with these libraries.\n"]
    for p in sorted(packages, key=lambda p: p["name"]):
        if not p["source"]:
            continue  # ours
        folder = Path(p["manifest_path"]).parent
        texts = [f for f in sorted(folder.iterdir()) if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE"))]
        if not texts and not p["license"]:
            sys.exit(f"{p['name']} says nothing about its license")
        out.append(f"\n{'=' * 80}\n{p['name']} {p['version']}: {p['license']}\n{p['repository'] or ''}\n")
        out += [f"\n--- {f.name}\n{f.read_text(encoding='utf-8', errors='replace')}" for f in texts]
    return "".join(out)


def nobody(entry):
    """An archive normally says who packed it: the name of the account on that computer."""
    entry.uid = entry.gid = 0
    entry.uname = entry.gname = ""
    return entry


def mac_app(folder, version):
    """Restitcher.app, with the plugins inside. Signed without a name: macOS won't open an app that isn't signed at all."""
    inside = folder / "Restitcher.app/Contents"
    (inside / "MacOS").mkdir(parents=True)
    (inside / "Resources").mkdir()
    shutil.move(folder / "restitcher-app", inside / "MacOS")
    for p in PROGRAMS[2:]:
        shutil.copy2(folder / p, inside / "MacOS")
    shutil.copy2(ROOT / "crates/app/assets/icon.icns", inside / "Resources")
    info = {"CFBundleName": "Restitcher", "CFBundleIdentifier": "io.github.restitcher", "CFBundleExecutable": "restitcher-app", "CFBundleIconFile": "icon",
            "CFBundlePackageType": "APPL", "CFBundleShortVersionString": version, "CFBundleVersion": version, "LSMinimumSystemVersion": "11.0",
            "NSHighResolutionCapable": True}
    (inside / "Info.plist").write_bytes(plistlib.dumps(info))
    if sys.platform == "darwin":
        run("codesign", "--force", "--deep", "--sign", "-", folder / "Restitcher.app")


def main(name, programs):
    windows = name.startswith("windows")
    end = ".exe" if windows else ""
    meta = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1", cwd=ROOT))
    version = next(p["version"] for p in meta["packages"] if p["name"] == "restitcher")
    dist = ROOT / "dist"
    dist.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory() as t:
        folder = Path(t) / f"restitcher-{version}-{name}"
        folder.mkdir()
        for p in PROGRAMS:
            shutil.copy2(Path(programs) / (p + end), folder)
        for f in ["README.md", "LICENSE-MIT", "LICENSE-APACHE", "docs/PLUGINS.md", "docs/FORMAT.md", "examples/plugin-template/restitcher-plugin-dots.py"]:
            (folder / f).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(ROOT / f, folder / f)
        shutil.copy2(ROOT / "crates/app/assets/Fredoka-OFL.txt", folder / "LICENSE-FONT.txt")
        if name.startswith("macos"):
            mac_app(folder, version)
        (folder / "LICENSES-LIBRARIES.txt").write_text(licenses(meta["packages"]), encoding="utf-8")
        if windows:
            done = shutil.make_archive(str(dist / folder.name), "zip", t, folder.name)
        else:
            done = str(dist / f"{folder.name}.tar.gz")
            with tarfile.open(done, "w:gz") as archive:
                archive.add(folder, folder.name, filter=nobody)
    with tempfile.TemporaryDirectory() as t:
        shutil.unpack_archive(done, t)
        program = Path(t) / Path(folder.name) / ("restitcher" + end)
        app = program.with_name("restitcher-app" + end)
        if name.startswith("macos"):
            app = program.with_name("Restitcher.app") / "Contents/MacOS/restitcher-app"
        # the app asks a new version this before it takes it as an update
        assert run(app, "--version").strip() == f"Restitcher {version}", "the app doesn't start"
        sample = ROOT / "tests/synthetic/shapes.svg"
        found = run(program, "plugins")
        for p in PROGRAMS[2:]:
            assert p.removeprefix("restitcher-plugin-") in found, f"{p} is not found"
        print(run(program, "convert", sample, Path(t) / "out.svg"))
        assert (Path(t) / "out.svg").stat().st_size > 1000
    print(done)


if __name__ == "__main__":
    main(*sys.argv[1:])
