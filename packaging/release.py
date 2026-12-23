"""Signs a release of Vela and puts it on GitHub.

usage: release.py FOLDER [--publish]

FOLDER holds the four files the packaging scripts made, all from the same
version. This adds latest.json, which tells Vela there is a new version, and
its signature. With --publish they go
on GitHub with the notes in docs/releases/VERSION.md.

The key is in ~/.vela-signing. Copies of Vela only take updates signed with
it, so keep a copy somewhere safe and never put it in the project. Signing
needs rsign: cargo install rsign2 --root target/tools
"""
import hashlib, json, pathlib, re, subprocess, sys

root = pathlib.Path(__file__).resolve().parent.parent
folder, publish = pathlib.Path(sys.argv[1]), "--publish" in sys.argv
key = pathlib.Path.home() / ".vela-signing" / "vela.key"
rsign = next((root / "target/tools/bin").glob("rsign*"))
version = re.search(r'^version = "(.*)"', (root / "Cargo.toml").read_text(encoding="utf8"), re.M)[1]
names = ["Vela-windows.exe", "Vela-mac.dmg", "Vela-linux.AppImage", "Vela-linux.deb"]
missing = [name for name in names if not (folder / name).is_file()]
if missing:
    sys.exit(f"{folder} has no {', '.join(missing)}")

latest = folder / "latest.json"
hashes = {name: hashlib.sha256((folder / name).read_bytes()).hexdigest() for name in names}
latest.write_text(json.dumps({"version": version, "files": hashes}, indent=1) + "\n", encoding="utf8", newline="\n")
signature = folder / "latest.json.minisig"
subprocess.run([rsign, "sign", "-W", "-s", key, "-x", signature, "-t", f"Vela {version}", latest], check=True)
shipped = re.search(r'^const KEY: &str = "(.*)";', (root / "src/update.rs").read_text(encoding="utf8"), re.M)[1]
subprocess.run([rsign, "verify", latest, "-x", signature, "-P", shipped], check=True)
print(f"Vela {version} is signed")
if publish:
    notes = root / f"docs/releases/{version}.md"
    files = [folder / name for name in names] + [latest, signature]
    subprocess.run(["gh", "release", "create", f"v{version}", *files, "--title", f"Vela {version}", "--notes-file", notes], cwd=root, check=True)
