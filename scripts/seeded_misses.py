#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Is scripts/seeded-misses.tsv still true of this checkout?

    python3 scripts/seeded_misses.py                  # places and tests, a moment
    python3 scripts/seeded_misses.py --draw SEED [--each 5] [--boards 3000]

Without options: every row's text stands at its line and column in src/, its verdict is one of the
three, and every test that a "caught" row names is in tests/. ``--draw`` then takes that many
"caught" and as many "equivalent" rows at random and plants each in a copy of HEAD
(external/faults-tree, as seeded_faults.py): a caught one must fail a test its row names, an
equivalent one must pass every test and leave the hashes of tests/sweep.rs as they are, which is
no proof (scripts/sweep.py). What does not build or hangs is NOT JUDGED. Any row that is not
as the list has it makes the exit status 1. Stdlib only.
"""

from __future__ import annotations

import argparse
import os
import random
import re
import subprocess
import sys
from pathlib import Path

from seeded_faults import ROOT, TARGET, TREE, near_cargo_toml, run

LIST = ROOT / "scripts" / "seeded-misses.tsv"
LIMIT = 900  # seconds for the tests and the sweep


def rows() -> list[tuple[int, list[str]]]:
    lines = enumerate(LIST.read_text().splitlines(), 1)
    return [(n, line.split("\t")) for n, line in lines if line and not line.startswith("#")]


def tests_of(row: list[str]) -> list[tuple[str, str]]:
    """The (file, function) pairs of a "caught" row."""
    return re.findall(r"(\w+):(\w+)", row[6])


def wrong(row: list[str]) -> str | None:
    if len(row) != 8:
        return f"{len(row)} fields, not 8"
    name, line, column, was, _, verdict, _, _ = row
    text = (ROOT / name).read_text().splitlines()
    at = text[int(line) - 1][int(column) - 1 :] if int(line) <= len(text) else ""
    if not was or not at.startswith(was):
        return f"{was!r} is not there, but {at[:20]!r}"
    if verdict not in ("caught", "equivalent", "open"):
        return f"no such verdict: {verdict}"
    if verdict == "caught" and not tests_of(row):
        return "caught, but no test is named"
    for file, function in tests_of(row) if verdict == "caught" else ():
        path = ROOT / "tests" / f"{file}.rs"
        if not path.exists() or not re.search(rf"\bfn {function}\b", path.read_text()):
            return f"no test {file}:{function}"
    return None


def cargo(*arguments: str, **environment: str) -> subprocess.CompletedProcess | None:
    command = ["cargo", "test", "--release", "--manifest-path", str(TREE / "Cargo.toml")]
    command += ["--target-dir", str(TARGET), *arguments]
    try:
        return run(command, env=dict(os.environ, **environment), timeout=LIMIT)
    except subprocess.TimeoutExpired:
        return None


def sweep(boards: int) -> str | None:
    out = TARGET / "sweep.txt"
    out.write_text("")
    done = cargo("--test", "sweep", "--", "--ignored", SWEEP_BOARDS=str(boards), SWEEP_OUT=str(out))
    text = out.read_text()
    return text if done and not done.returncode and len(text.splitlines()) == boards else None


def plant(row: list[str], boards: int, before: str) -> tuple[bool | None, str]:
    """(as the list has it, what was seen)"""
    name, line, column, was, fault, verdict, _, _ = row
    lines = (TREE / name).read_text().split("\n")
    text, at = lines[int(line) - 1], int(column) - 1
    assert text.startswith(was, at)
    new = "" if fault == "(taken out)" else fault
    lines[int(line) - 1] = text[:at] + new + text[at + len(was) :]
    (TREE / name).write_text("\n".join(lines))
    build = cargo("--no-run")
    if build is None or build.returncode:
        return None, "does not build"
    done = cargo("--no-fail-fast")
    if done is None:
        return None, "the tests hang"
    failed = sorted(set(re.findall(r"^test (\S+) \.\.\. FAILED$", done.stdout, re.M)))
    if bool(done.returncode) != bool(failed):
        return None, f"cargo ended with {done.returncode}, {len(failed)} tests failed"
    if verdict == "caught":
        named = [function for _, function in tests_of(row) if function in failed]
        return bool(named), f"{len(failed)} failed, of those named {len(named)}"
    after = sweep(boards)
    if after is None:
        return None, "the sweep gave no answer"
    moved = sum(a != b for a, b in zip(before.splitlines(), after.splitlines(), strict=True))
    return not failed and not moved, f"{len(failed)} failed, {moved} of {boards} boards differ"


def draw(seed: int, each: int, boards: int) -> int:
    if not TREE.exists():
        run(["git", "-C", str(ROOT), "worktree", "add", "--detach", str(TREE), "HEAD"], check=True)
    head = run(["git", "-C", str(ROOT), "rev-parse", "HEAD"]).stdout.strip()
    chosen = random.Random(seed)
    picked = [
        row
        for verdict in ("caught", "equivalent")
        for row in chosen.sample([r for r in rows() if r[1][5] == verdict], each)
    ]

    def clean() -> None:
        run(["git", "-C", str(TREE), "checkout", "--force", "--detach", head], check=True)
        near_cargo_toml()

    clean()
    done = cargo("--no-fail-fast")
    before = sweep(boards)
    if done is None or done.returncode or before is None:
        print("FAIL: the tests or the sweep do not pass without a fault")
        return 1
    print("nothing planted: every test passes", flush=True)
    bad = 0
    for number, row in picked:
        clean()
        good, seen = plant(row, boards, before)
        bad += not good
        answer = {True: "as listed", False: "NOT AS LISTED", None: "NOT JUDGED"}[good]
        print(f"line {number}: {' '.join(row[:3])} {row[3]} -> {row[4]}, {row[5]}: {answer}"
              f" ({seen})", flush=True)
    clean()
    return bool(bad)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--draw", type=int, metavar="SEED")
    parser.add_argument("--each", type=int, default=5)
    parser.add_argument("--boards", type=int, default=3000)
    options = parser.parse_args()
    found = [(number, wrong(row)) for number, row in rows()]
    bad = [f"{LIST.name} {number}: {why}" for number, why in found if why]
    print("\n".join([*bad, f"{len(found) - len(bad)} of {len(found)} rows stand"]))
    if bad or not found:
        return 1
    return 0 if options.draw is None else draw(options.draw, options.each, options.boards)


if __name__ == "__main__":
    sys.exit(main())
