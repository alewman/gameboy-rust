#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""The lockstep gate: run each case on both boards and compare the traces.

Each case of ``scripts/cases.tsv`` runs ``gameboy-trace`` (this board) and
``scripts/gameboy_trace.py`` on the reference's interpreter (``external/venv``, gameboy-python
at ``gameboy-rust-pin-2``), into ``external/traces/``, several at a time under ``nice``; the two
traces are compared line for line (one line per 70,224 T slice: CPU state, board time, timer,
PPU and DMA position, a CRC of every bus M-cycle and a CRC of the finished picture). A case
passes when they are identical; otherwise the first differing line is reported. Rerun the case
with ``--detail SLICE`` on both tools to see the M-cycles of that slice.

    lockstep.py [--only REGEX] [--jobs N] [--cases FILE] [--rust PATH] [--keep]
                [--reference-cache DIR] [--extra ARGS]

Case variables (``$GBTR``, ``$MTS``, ``$NOINTRO``, ``$INPUTS``, ``$SGBBOOT``, ``$SGB2BOOT``)
come from the environment, with the defaults below; the SGB boot ROMs default to MAME's
``sns_rom_sgb.zip`` / ``sns_rom_sgb2.zip`` in a directory of ``$MAME_ROMPATH`` (``;``-separated;
quote them in a case: the path may hold spaces). Stdlib only.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import re
import shlex
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
DEFAULTS = {
    "GBTR": str(ROOT / "external/gameboy-python/tests/test_roms/gbtr"),
    "MTS": str(ROOT / "external/gameboy-python/tests/test_roms/mts-20260714-0944-31510e1"),
    "NOINTRO": os.environ.get("NO_INTRO_DIR", "No-Intro"),
    "INPUTS": str(HERE / "inputs"),
}


def mame_set(name: str) -> str:
    """The first ``name`` in a directory of $MAME_ROMPATH (else the bare name)."""
    for folder in os.environ.get("MAME_ROMPATH", "").split(";"):
        if folder and (Path(folder) / name).is_file():
            return str(Path(folder) / name)
    return name


DEFAULTS["SGBBOOT"] = mame_set("sns_rom_sgb.zip")
DEFAULTS["SGB2BOOT"] = mame_set("sns_rom_sgb2.zip")
PYTHON = Path(os.environ.get("GAMEBOY_REFERENCE_PYTHON", ROOT / "external" / "venv" / "bin" / "python"))


# external/: the reference, at the commit docs/status.md names (its pyproject pins its cores)
PINS = {"gameboy-python": "56b006f"}
CLONES = tuple(PINS)


def reference_key(driver: Path) -> str:
    """The cache's folder: the reference's commits and this gate's driver, so that no other
    reference's traces, and no older driver's, are read as this one's."""
    parts = []
    for name in CLONES:
        clone = ["git", "-C", str(ROOT / "external" / name)]
        head = subprocess.run([*clone, "rev-parse", "--short=7", "HEAD"], capture_output=True, text=True)
        changed = subprocess.run([*clone, "status", "--porcelain", "--untracked-files=no", "--", "src"],
                                 capture_output=True, text=True)  # fmt: skip
        if head.returncode or changed.returncode or changed.stdout.strip():
            raise SystemExit(f"external/{name} is no clean clone of the reference: NOT RUN")
        if head.stdout.strip() != PINS[name]:
            raise SystemExit(f"NOT RUN: external/{name} is at {head.stdout.strip()}, not {PINS[name]}")
        parts.append(head.stdout.strip())
    return "-".join([*parts, hashlib.sha256(driver.read_bytes()).hexdigest()[:8]])


#: Run by the reference's interpreter: the commit a core was installed from (pip's
#: ``direct_url.json``), or that of the unchanged checkout it is imported from.
CORE_COMMIT = """
import importlib.metadata as m, importlib.util as u, json, subprocess, sys
name = sys.argv[1]
try:
    url = json.loads(m.distribution(name).read_text("direct_url.json") or "{}")
except m.PackageNotFoundError:
    url = {}
commit = url.get("vcs_info", {}).get("commit_id")
if not commit:
    spec = u.find_spec(name.replace("-", "_")) or u.find_spec(name.replace("-", "_").removesuffix("_python"))
    if spec is None:
        raise SystemExit("not installed")
    git = ["git", "-C", list(spec.submodule_search_locations)[0]]
    ask = lambda *a: subprocess.run([*git, *a], capture_output=True, text=True, check=True).stdout.strip()
    commit = ask("rev-parse", "HEAD") + (" with changed files" if ask("status", "--porcelain", "-uno") else "")
print(commit)
"""


def require_cores() -> None:
    """Refuse (NOT RUN) an interpreter whose cores are not at the commits the reference's
    pyproject.toml pins: an installation of an earlier pin looks the same otherwise."""
    if not PYTHON.exists():
        return  # only cached traces of this reference can be judged: a missing one fails its case
    text = (ROOT / "external" / CLONES[0] / "pyproject.toml").read_text()
    pins = dict(re.findall(r'^\s*"([a-z0-9-]+) @ git\+[^"@]*@([0-9a-f]{40})"', text, re.M))
    if not {"sm83-python", "gb-apu-python"} <= set(pins):
        raise SystemExit("NOT RUN: the reference's pyproject.toml pins no cores")
    for name, wanted in pins.items():
        found = subprocess.run([str(PYTHON), "-c", CORE_COMMIT, name], capture_output=True, text=True, cwd="/")
        if found.stdout.strip() != wanted:
            what = found.stdout.strip()[:60] or found.stderr.strip()[-200:]
            raise SystemExit(f"NOT RUN: the reference's {name} is {what}, not {wanted[:7]}")


def cases(table: Path) -> list[tuple[str, int, str, list[str]]]:
    env = {**DEFAULTS, **{k: os.environ[k] for k in DEFAULTS if k in os.environ}}
    rows = []
    for line in table.read_text().splitlines():
        if not line or line.startswith("#"):
            continue
        name, slices, rom, args = (line.split("\t") + [""])[:4]
        for key, value in env.items():
            rom = rom.replace(f"${key}", value)
            args = args.replace(f"${key}", value)
        rows.append((name, int(slices), rom, shlex.split(args)))
    return rows


def one(case, rust: Path, traces: Path, keep: bool, cache: Path | None, extra: list[str],
        save_half: bool = False):
    name, slices, rom, args = case
    safe = re.sub(r"[^A-Za-z0-9._-]+", "_", name)
    ref, ours = traces / f"{safe}.ref", traces / f"{safe}.rust"
    if cache is not None:
        # --save-at is this board's alone (the reference runs uninterrupted): not part of the tag
        shown = re.sub(r"--save-at\s+\S+", "", " ".join(extra)).strip()
        tag = re.sub(r"[^A-Za-z0-9._-]+", "_", shown) or "plain"
        ref = cache / f"{safe}.{slices}.{tag}.ref"  # the reference's trace does not change
    common = [rom, "--slices", str(slices), *args, *extra]
    if save_half:
        common += ["--save-at", str(slices // 2)]
    began = time.monotonic()
    if cache is None or not ref.is_file():
        partial = ref.with_suffix(".part")
        reference = subprocess.run(
            ["nice", str(PYTHON), str(HERE / "gameboy_trace.py"), *common, "--out", str(partial)],
            capture_output=True,
            text=True,
            cwd="/",
            env={**os.environ, "PYPY_GC_NURSERY": os.environ.get("PYPY_GC_NURSERY", "1M"),
                 "PYTHONPATH": os.pathsep.join(str(ROOT / "external" / n / "src") for n in CLONES)},
        )
        if reference.returncode:
            partial.unlink(missing_ok=True)
            return name, False, "reference failed: " + reference.stderr.strip()[-300:]
        if not partial.is_file() or not partial.stat().st_size:
            partial.unlink(missing_ok=True)
            return name, False, "the reference wrote no trace"
        partial.rename(ref)
    if not ref.stat().st_size:
        return name, False, f"the reference's cached trace is empty: {ref}"
    ours.unlink(missing_ok=True)  # never judge an earlier run's trace
    board = subprocess.run(
        ["nice", str(rust), *common, "--out", str(ours)], capture_output=True, text=True
    )
    if board.returncode:
        return name, False, "rust failed: " + board.stderr.strip()[-300:]
    if not ours.is_file() or not ours.stat().st_size:
        return name, False, "the Rust side wrote no trace"
    seconds = time.monotonic() - began
    with ref.open() as a, ours.open() as b:
        for number, (left, right) in enumerate(zip(a, b)):
            if left != right:
                return (
                    name,
                    False,
                    f"line {number}: reference {left.strip()!r}\n      rust      {right.strip()!r}",
                )
    if ref.stat().st_size != ours.stat().st_size:
        return name, False, "one trace is longer"
    if not keep:
        if cache is None:
            ref.unlink()
        ours.unlink()
    return name, True, f"identical, {slices} slices ({seconds:.0f} s)"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--only", help="a regular expression on the case name")
    parser.add_argument("--jobs", type=int, default=10)
    parser.add_argument("--cases", type=Path, default=HERE / "cases.tsv")
    parser.add_argument("--rust", type=Path, help="a trace binary to judge instead of this tree's")
    parser.add_argument("--traces", type=Path, default=ROOT / "external" / "traces")
    parser.add_argument("--keep", action="store_true", help="keep the traces of identical cases")
    parser.add_argument("--reference-cache", type=Path, help="reuse the reference's traces here")
    parser.add_argument("--extra", default="", help="arguments added to every case (both sides); "
                        "use --extra=... for ones that start with --")
    parser.add_argument("--save-at-half", action="store_true",
                        help="the save-state round trip: this board saves and reloads its state "
                             "half way through each case (gameboy-trace --save-at)")
    args = parser.parse_args()
    key = reference_key(HERE / "gameboy_trace.py")
    require_cores()
    rust = args.rust
    if rust is None:
        manifest = str(ROOT / "Cargo.toml")
        build = subprocess.run(["cargo", "build", "--release", "-q", "--manifest-path", manifest])
        if build.returncode:
            return 1
        rust = ROOT / "target" / "release" / "gameboy-trace"
    args.traces = args.traces.resolve()  # the reference runs from / (no stray imports)
    args.traces.mkdir(parents=True, exist_ok=True)
    if args.reference_cache:
        args.reference_cache = args.reference_cache.resolve() / key
        args.reference_cache.mkdir(parents=True, exist_ok=True)
    todo = [c for c in cases(args.cases) if not args.only or re.search(args.only, c[0])]
    if not todo:
        print("NOT RUN: no case of the tables was chosen (0 of 0)")
        return 2
    todo.sort(key=lambda c: -c[1])  # the longest first, so the pool does not end on one long case
    extra = shlex.split(args.extra)
    failed = 0

    def run(case):
        return one(case, rust, args.traces, args.keep, args.reference_cache, extra,
                   args.save_at_half)

    with ThreadPoolExecutor(args.jobs) as pool:
        for name, ok, text in pool.map(run, todo):
            print(f"{name}: {text}", flush=True)
            failed += not ok
    print(f"{len(todo) - failed} of {len(todo)} cases identical")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
