"""Assemble a local review candidate from the exact upstream Git objects.

No download, build, application code, installation, or push is performed.
Pass an already fetched, read-only upstream checkout holding the pinned commit.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys

BASE = Path(__file__).resolve().parent
IMMUTABLE = (
    "LICENSE", "THIRD-PARTY-NOTICES.md", "Directory.Packages.props", "global.json",
    "src/Filee.Engines/Infrastructure/engines.json",
    "src/Filee.Engines/Infrastructure/ocr-languages.json",
)
FORBIDDEN_PREFIXES = (".git", ".github/", "installer/")


def git(root: Path, *args: str, data: bytes | None = None) -> bytes:
    """Local Git invocation with no inherited credentials, configs or hooks."""
    env = {
        key: value for key, value in os.environ.items()
        if not key.startswith(("GIT_", "GH_", "GITHUB_"))
    }
    env.update(
        GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
        GIT_NO_REPLACE_OBJECTS="1", GIT_TERMINAL_PROMPT="0",
        GIT_LFS_SKIP_SMUDGE="1",
    )
    cmd = [
        "git", "-C", str(root), "-c", "core.hooksPath=/dev/null",
        "-c", "core.autocrlf=false", "-c", "credential.helper=",
        "-c", "protocol.ext.allow=never", "-c", "protocol.file.allow=always",
        "-c", "fetch.fsckObjects=true", *args,
    ]
    return subprocess.check_output(cmd, input=data, env=env)


def ensure_hash(value: str, length: int) -> None:
    if not isinstance(value, str) or len(value) != length or not re.fullmatch("[0-9a-f]+", value):
        raise ValueError("Invalid pinned digest")


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def clean_path(name: str) -> bool:
    parts = PurePosixPath(name).parts
    return (not re.search(r"[\\:\x00-\x1f]", name)
            and bool(parts) and parts[0] not in {"/", ".", ".."}
            and not ({"..", ".git"} & set(parts)))


def pinned() -> tuple[dict, list[tuple[dict, Path]]]:
    doc = json.loads((BASE / "manifest.json").read_text(encoding="utf-8"))
    ensure_hash(doc["upstream"]["commit"], 40)
    ensure_hash(doc["upstream"]["tree"], 40)
    patches: list[tuple[dict, Path]] = []
    names: set[str] = set()
    for record in doc["patches"]:
        name = record["file"]
        ensure_hash(record["sha256"], 64)
        if not re.fullmatch(r"patches/[0-9]{4}-[a-z0-9-]+\.patch", name) or name in names:
            raise ValueError(f"Invalid patch path: {name}")
        names.add(name)
        path = BASE / name
        if not path.is_file() or path.is_symlink() or sha256(path) != record["sha256"]:
            raise ValueError(f"Patch does not match the pinned digest: {name}")
        if record["status"] not in {"include", "awaiting-validation", "optional"}:
            raise ValueError(f"Invalid patch status: {record['status']}")
        patches.append((record, path))
    if [x[0]["file"] for x in patches] != sorted(names):
        raise ValueError("Patch order must match the numbered paths")
    return doc["upstream"], patches


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--verify-only", action="store_true", help="Check and report the patch inventory without assembling")
    ap.add_argument("--upstream", type=Path, help="trusted local git checkout with the pinned upstream commit")
    ap.add_argument("--output", type=Path, help="new output path (must not exist)")
    args = ap.parse_args()
    upstream, patches = pinned()
    if args.verify_only:
        print(json.dumps({"upstream": upstream, "patches": [d for d, _ in patches]}, indent=2))
        return 0
    if args.upstream is None or args.output is None:
        ap.error("--upstream and --output are required to assemble")
    upstream_dir, out = args.upstream.resolve(strict=True), args.output.resolve()
    if args.output.is_symlink() or args.output.exists():
        ap.error("--output must be new; no existing files were changed")
    if out.is_relative_to(upstream_dir) or upstream_dir.is_relative_to(out) or out.is_relative_to(BASE):
        ap.error("--output must be outside the input and overlay checkouts")
    commit, tree = upstream["commit"], upstream["tree"]
    if (git(upstream_dir, "rev-parse", f"{commit}^{{commit}}").decode().strip() != commit
            or git(upstream_dir, "rev-parse", f"{commit}^{{tree}}").decode().strip() != tree):
        raise ValueError("Input checkout lacks the exact verified upstream objects")

    selected = [x for x in patches if x[0]["status"] == "include"]
    if not selected:
        ap.error("no integration patch has been approved for inclusion")
    out.mkdir()
    git(out, "-c", "init.templateDir=", "init", "-q", "--initial-branch=ferrilee-candidate")
    git(out, "fetch", "--no-tags", "--depth=1", str(upstream_dir), commit)
    git(out, "fsck", "--strict", "--no-dangling")
    git(out, "checkout", "--detach", "-q", commit)
    if git(out, "status", "--porcelain=v1") or git(out, "write-tree").decode().strip() != tree:
        raise ValueError("Could not reproduce the original tree")
    for row, patch in selected:
        # Verify the projected paths before any patch data is written.
        names = [p.decode("utf-8") for p in git(out, "apply", "--numstat", "-z", str(patch)).split(b"\0") if p]
        changed = [entry.split("\t", 2)[2] for entry in names]
        if changed != row["paths"] or any(not clean_path(n) or n in IMMUTABLE or n.startswith(FORBIDDEN_PREFIXES) for n in changed):
            raise ValueError(f"Patch scope changed: {row['file']}")
        git(out, "apply", "--check", "--index", str(patch))
        git(out, "apply", "--index", str(patch))
    git(out, "diff", "--cached", "--exit-code", "--", *IMMUTABLE)
    print(json.dumps({
        "upstream_commit": commit,
        "upstream_tree": tree,
        "integrated_tree": git(out, "write-tree").decode().strip(),
        "applied": [d["file"] for d, _ in selected],
        "deferred": [d["file"] for d, _ in patches if d["status"] != "include"],
    }, indent=2))
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (ValueError, OSError, subprocess.CalledProcessError) as ex:
        print(f"Candidate assembly failed: {ex}", file=sys.stderr)
        raise SystemExit(1)
