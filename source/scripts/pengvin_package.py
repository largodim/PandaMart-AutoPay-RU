"""Build a local PengVIn package. No uploads or edits to a previous package."""
import argparse
import csv
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def validate_release(release, revision):
    """Check each source file before using it. Never follow archive symlinks."""
    files = {}
    for path in release.rglob("*"):
        if path.is_symlink() or not (path.is_file() or path.is_dir()):
            raise ValueError(f"unsupported release entry {path}")
        if path.is_file() and path != release / "SHA256SUMS.txt":
            files[path.relative_to(release).as_posix()] = path

    for line in (release / "SHA256SUMS.txt").read_text(encoding="utf-8-sig").splitlines():
        expected, _, name = line.partition("  ")
        path = files.pop(name, None)
        if path is None or digest(path) != expected.lower():
            raise ValueError(f"bad or duplicate checksum for {name}")
    if files:
        raise ValueError(f"unverified release file {next(iter(files))}")

    dlls = list((release / "mods").glob("phonemod*.dll"))
    match = len(dlls) == 1 and re.fullmatch(r"phonemod-v(\d+(?:\.\d+)*)\.dll", dlls[0].name)
    if not match:
        raise ValueError("expected one versioned Windows DLL")
    notice = (release / "NOTICE.txt").read_text(encoding="utf-8-sig")
    if re.findall(r"^Source commit ([0-9a-f]{40})\.$", notice, re.MULTILINE) != [revision]:
        raise ValueError("release and source revisions differ")
    for name in ["LICENSE-GPL-3.0.txt", "LICENSE-PandaMart-MIT.txt", "LICENSE-VODKA.txt", "mods/pandamart.ini"]:
        if not (release / name).is_file():
            raise ValueError(f"missing required file {name}")
    if not (release / "licenses").is_dir() or not (release / "mods/catalog").is_dir():
        raise ValueError("missing licenses or catalog directory")
    return match.group(1), notice


def verify_gallery(folder):
    items = re.findall(r'^\s*item\(\s*K::(FURNITURE_\w+),\s*"[^"]+",\s*"([a-z0-9_]+)"',
                       (ROOT / "apps/larp/src/shopfurnitureplan.rs").read_text(), re.MULTILINE)
    with (folder / "manifest.csv").open(encoding="utf-8-sig", newline="") as stream:
        rows = list(csv.DictReader(stream))
    if not items or len(rows) != len(items) or len(list(folder.glob("*.png"))) != len(items):
        raise ValueError("incomplete Pandakea gallery")
    for i, (row, item) in enumerate(zip(rows, items)):
        if (int(row["id"]) != i or (row["key"], row["model"]) != item
                or row["sha256"].lower() != digest(folder / f"{i:02}.png")):
            raise ValueError(f"wrong Pandakea photo for slot {i}")


def package(release):
    out = ROOT / "dist/PandaMart"
    if out.exists() or out.is_symlink():
        raise FileExistsError(f"keep or move existing {out} before packaging")
    revision = subprocess.check_output(["git", "rev-parse", "--verify", "HEAD"], cwd=ROOT, text=True).strip()
    if subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT):
        raise ValueError("use a clean release checkout")
    version, notice = validate_release(release, revision)
    env = os.environ.copy()
    if env.get("PANDAKEA_PHOTOS"):
        gallery = Path(env["PANDAKEA_PHOTOS"]).resolve(strict=True)
        verify_gallery(gallery)
        env["PANDAKEA_PHOTOS"] = str(gallery)
    else:
        print("No PANDAKEA_PHOTOS set. This build omits the optional embedded furniture gallery.")

    workspace = ROOT / "pengvin"
    env["CARGO_BUILD_TARGET"] = "x86_64-unknown-linux-gnu"
    env["CARGO_TARGET_DIR"] = str(workspace / "target")
    for command in [["test", "--workspace"], ["build", "-p", "phonemod"]]:
        subprocess.run(["cargo", *command, "--release", "--locked"], cwd=workspace, check=True, env=env)

    out.parent.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent) as staging:
        mod = Path(staging) / "PandaMart"
        mod.mkdir()
        shutil.copytree(release / "mods/catalog", mod / "catalog")
        shutil.copytree(release / "licenses", mod / "licenses")
        for path in [release / "mods/pandamart.ini", *release.glob("LICENSE-*.txt")]:
            shutil.copyfile(path, mod / path.name)
        note = re.sub(r"^This package supplies .*", "This package supplies libphonemod.so for PengVIn.",
                      notice, flags=re.MULTILINE)
        note = note.replace("The complete source, build scripts and shaders are in source.zip.",
                            "See source.zip in the matching PandaMart release.")
        (mod / "NOTICE.txt").write_text(note + "\nPengVIn port contributed by hlriffel.\n", encoding="utf-8")
        template = (workspace / "mod.toml").read_text()
        (mod / "mod.toml").write_text(template.replace("@VERSION@", version))
        subprocess.run(["strip", "--strip-debug", "-o", mod / "libphonemod.so",
                        workspace / "target/x86_64-unknown-linux-gnu/release/libphonemod.so"], check=True)
        entries = sorted(p for p in mod.rglob("*") if p.is_file())
        (mod / "SHA256SUMS.txt").write_text("".join(f"{digest(p)}  {p.relative_to(mod)}\n" for p in entries))
        mod.rename(out)
    print(f"Created {out} from {revision}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("release", type=Path, help="folder of the unpacked Windows release")
    try:
        package(parser.parse_args().release.resolve(strict=True))
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"{error}\n")
