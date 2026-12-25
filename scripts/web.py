#!/usr/bin/env python3
"""Build the web page: python3 scripts/web.py   ->  dist/web, ready to be served from any folder

Needs `rustup target add wasm32-unknown-unknown`, wasm-bindgen in the version Cargo.lock names, and wasm-opt (from Binaryen).
To look at it: python3 -m http.server --bind 127.0.0.1 --directory dist/web
"""
import gzip
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGET = "wasm32-unknown-unknown"
# A design can be nested deeply, and a browser gives a program only 1 MB for that. On a computer it is 8.
STACK = "-C link-arg=-zstack-size=8388608"


def run(*command, **more):
    print("+", *command, flush=True)
    return subprocess.run([str(c) for c in command], check=True, cwd=ROOT, encoding="utf-8", **more).stdout


def main():
    sys.path.insert(0, str(ROOT / "scripts"))
    from package import licenses

    want = re.search(r'name = "wasm-bindgen"\nversion = "(.+)"', (ROOT / "Cargo.lock").read_text(encoding="utf-8"))[1]
    have = run("wasm-bindgen", "--version", stdout=subprocess.PIPE).split()[-1]
    if have != want:
        sys.exit(f"wasm-bindgen is {have}, but Cargo.lock has {want}: cargo install --locked wasm-bindgen-cli --version {want}")
    run("cargo", "rustc", "--locked", "-p", "restitcher-web", "--target", TARGET, "--profile", "web", "--crate-type", "cdylib",
        env={**os.environ, "CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS": STACK})
    meta = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", TARGET, stdout=subprocess.PIPE))

    site = ROOT / "dist/web"
    if site.exists():
        shutil.rmtree(site)
    app = site / "app"
    built = Path(meta["target_directory"]) / TARGET / "web/restitcher_web.wasm"
    run("wasm-bindgen", "--target", "web", "--no-typescript", "--out-name", "restitcher", "--out-dir", app, built)
    program = app / "restitcher_bg.wasm"
    run("wasm-opt", "-Os", "--strip-debug", "--strip-producers", "-o", program, program)
    for f in ["page.js", "worker.js", "old.js"]:
        shutil.copy2(ROOT / "web" / f, app)
    shutil.copy2(ROOT / "crates/app/assets/icon.png", app)
    text = licenses(meta["packages"]) + "\n" + "=" * 80 + "\nThe font\n\n" + (ROOT / "crates/app/assets/Fredoka-OFL.txt").read_text(encoding="utf-8")
    (site / "licenses.txt").write_text(text, encoding="utf-8")

    # Browsers keep files for a while. With a name of its own, one version never gets a part of another.
    total = hashlib.sha256(b"".join(f.read_bytes() for f in sorted(app.iterdir()))).hexdigest()[:10]
    app.rename(site / f"app-{total}")
    page = (ROOT / "web/index.html").read_text(encoding="utf-8")
    (site / "index.html").write_text(page.replace('"app/', f'"app-{total}/'), encoding="utf-8")
    for f in sorted(p for p in site.rglob("*") if p.is_file()):
        data = f.read_bytes()
        print(f"{len(data):>9} bytes, {len(gzip.compress(data)):>8} packed  {f.relative_to(site)}")


if __name__ == "__main__":
    main()
