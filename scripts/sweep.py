#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Does a change show? Random boards on this checkout and on REF, one hash of each compared.

    python3 scripts/sweep.py [REF] [--boards N]

For a change that should show nothing: a statement taken out because it looks dead, a rewrite, a
seeded fault that was read as equivalent. Make the change here, uncommitted or not, and compare
with REF (HEAD unless given). The boards that differ are named by number, machine and kind, and
the exit status is 1; ``SWEEP_BOARDS`` and the number find one again in ``tests/sweep.rs``, whose
first lines say what the boards run, what the hash sees and WHAT IT DOES NOT SEE (the cartridges,
the Super Game Boy, STOP, a boot ROM, the sound's mixer).

No difference is not a proof. Of 40 faults in the PPU, the board and their small chips that a
test does catch, 27 showed here with 3000 boards when this was written; so a place in question
needs a second fault beside it, one that must show, before its silence says anything. The
hashes are this file's own: they cannot be compared between versions of it.

REF goes to external/sweep/tree with this checkout's tests/sweep.rs and tests/common, so both
sides run the same boards. Stdlib only.
"""

from __future__ import annotations

import argparse
import io
import os
import shutil
import subprocess
import sys
import tarfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / "external" / "sweep"
#: the path dependencies of Cargo.toml, beside this repository
BESIDE = ("sm83-rust", "gb-apu-rust")


def old_tree(ref: str) -> Path:
    tree = WORK / "tree"
    shutil.rmtree(tree, ignore_errors=True)
    tree.mkdir(parents=True)
    command = ["git", "archive", ref]
    packed = subprocess.run(command, cwd=ROOT, check=True, capture_output=True).stdout
    with tarfile.open(fileobj=io.BytesIO(packed)) as archive:
        archive.extractall(tree, filter="data")
    for path in (tree / "src").rglob("*.rs"):
        path.touch()  # the archive has the commit's time, and cargo would take an old build for new
    shutil.copy(ROOT / "tests" / "sweep.rs", tree / "tests")
    shutil.copytree(ROOT / "tests" / "common", tree / "tests" / "common", dirs_exist_ok=True)
    for name in BESIDE:
        link = WORK / name
        if not link.is_symlink():
            link.symlink_to(ROOT.parent / name)
    return tree


def hashes(tree: Path, name: str, boards: int) -> list[str]:
    out = WORK / f"{name}.txt"
    out.unlink(missing_ok=True)
    env = dict(os.environ, SWEEP_BOARDS=str(boards), SWEEP_OUT=str(out))
    env["CARGO_TARGET_DIR"] = str(WORK / f"target-{name}")
    command = ["cargo", "test", "--release", "--test", "sweep", "--", "--ignored"]
    run = subprocess.run(command, cwd=tree, env=env, capture_output=True, text=True, check=False)
    if run.returncode:
        sys.exit(f"{name}: did not build or stopped\n{run.stdout[-1500:]}{run.stderr[-1500:]}")
    lines = out.read_text().splitlines()
    assert len(lines) == boards
    return lines


def main() -> int:
    parser = argparse.ArgumentParser(description="Does a change show on random boards?")
    parser.add_argument("ref", nargs="?", default="HEAD")
    parser.add_argument("--boards", type=int, default=3000)
    args = parser.parse_args()
    before = hashes(old_tree(args.ref), "ref", args.boards)
    after = hashes(ROOT, "here", args.boards)
    differ = [new.split(" ", 1)[1] for old, new in zip(before, after, strict=True) if old != new]
    print(*differ[:20], sep="\n", end="\n" if differ else "")
    print(f"{len(differ)} of {args.boards} boards differ from {args.ref}")
    return bool(differ)


if __name__ == "__main__":
    sys.exit(main())
