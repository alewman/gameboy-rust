#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# The gate: the rungs of docs/status.md in order, stopping at the first that fails.
#
#   scripts/ladder.sh            # JOBS=3 by default
#   SMOKE=1 scripts/ladder.sh    # stop after the first group (a few minutes): between edits
#   FAULTS=1 scripts/ladder.sh   # ... and the seeded faults at the end (hours)
#
# The reference is the clone in external/gameboy-python at the commit docs/status.md names. Its
# traces are kept in external/refcache and its suite results in external/suite-ref (suite-ref.jsonl,
# audio-ref.txt), each in a folder named by the reference's commit and the driver scripts' hash;
# what is missing there is made, which takes hours from nothing. A folder made before that
# naming, and known to be this reference's, can be moved into place by hand.
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT" || exit 1
export PYPY_GC_NURSERY=${PYPY_GC_NURSERY:-1M}
JOBS=${JOBS:-3}
REF=external/gameboy-python
PYTHON=external/venv/bin/python
OUT=external/ladder
fail() { echo "LADDER FAILED: $*"; exit 1; }
[ -d "$REF/.git" ] || fail "no clone of the reference at $REF"
[ -z "$(git -C "$REF" status --porcelain --untracked-files=no -- src scripts)" ] || fail "$REF is changed"
SUITE=external/suite-ref/$(git -C "$REF" rev-parse --short=7 HEAD)-$(cat scripts/suite_jobs.py scripts/suite_ref.py | sha256sum | cut -c1-8)
mkdir -p "$OUT" "$SUITE" || exit 1
# never judge an earlier run's output
rm -f "$OUT/dmg.txt" "$OUT/cgbc.txt" "$OUT/audio.txt" "$OUT/suite-jobs.jsonl" "$OUT/suite-rust.jsonl"
# the SGB boot ROMs ($SGBBOOT, $SGB2BOOT) are MAME device sets: add the bios-devices directory
# beside $MAME_ROMPATH's when it is not there already
if [ -n "${MAME_ROMPATH:-}" ] && [[ $MAME_ROMPATH != *bios-devices* ]]; then
    MAME_ROMPATH="$MAME_ROMPATH;$(dirname "${MAME_ROMPATH%%;*}")/ROMs (bios-devices)"
    export MAME_ROMPATH
fi

table() { # name, then lockstep.py's further arguments
    local name=$1 log line
    shift
    log="$OUT/$name$(printf '%s' "$@" | tr -c 'a-zA-Z0-9-' '_').log"
    nice python3 scripts/lockstep.py --reference-cache external/refcache --jobs "$JOBS" \
        --cases "scripts/$name.tsv" "$@" > "$log" 2>&1 || { cat "$log"; fail "$name $*"; }
    line=$(tail -1 "$log")
    # an empty selection also exits 0: ask for the count
    [[ $line =~ ^([1-9][0-9]*)\ of\ ([0-9]+)\ cases\ identical$ && ${BASH_REMATCH[1]} == "${BASH_REMATCH[2]}" ]] \
        || fail "$name $*: $line"
    echo "$name $*: $line"
}
both() { table "$@"; table "$@" --save-at-half; }

echo "gameboy-rust $(git rev-parse --short HEAD), reference $(git -C "$REF" rev-parse --short HEAD)"
cargo fmt --check || fail "cargo fmt"
python3 scripts/seeded_misses.py || fail "seeded-misses.tsv: a row that no longer stands"
cargo clippy --release -q --all-targets -- -D warnings || fail "cargo clippy"
cargo build --release -q || fail "build"
cargo test --release > "$OUT/test.log" 2>&1 || { cat "$OUT/test.log"; fail "cargo test"; }
echo "cargo test: $(grep -oE '[0-9]+ passed' "$OUT/test.log" | awk '{n += $1} END {print n}') pass"
both cases-rung5 --only 'huc|mani|mmm01'
[ -z "${SMOKE:-}" ] || { echo "SMOKE PASSES"; exit 0; }

for f in "$REF"/tests/test_roms/gbtr/blargg/cpu_instrs/individual/*.gb; do
    target/release/gameboy "$f" --protocol blargg-serial --max-frames 2000 > /dev/null 2>&1 \
        || fail "rung 1: $f"
done
echo "rung 1: blargg cpu_instrs pass"
both cases
both cases-rung3
both cases-rung5
both cases-rung6
both cases-oamdma-cgb
both cases-sgb
both cases-rung7 --extra=--audio

S=target/release/gameboy-suite
nice $S gambatte --skip-boot --jobs "$JOBS" --write "$OUT/dmg.txt" | tail -1 || fail "Gambatte DMG-08"
cmp -s <(sort "$OUT/dmg.txt") <(sort "$REF/tests/gambatte_dmg08_pass.txt") || fail "Gambatte DMG-08 list"
nice $S gambatte --cgb --machine cgb-c --skip-boot --jobs "$JOBS" --write "$OUT/cgbc.txt" | tail -1 \
    || fail "Gambatte CGB-04c"
cmp -s <(sort "$OUT/cgbc.txt") <(sort "$REF/tests/gambatte_cgb04c_pass.txt") || fail "Gambatte CGB-04c list"
echo "Gambatte: both pass lists exact"
line=$(nice $S mealybug-dmg --jobs "$JOBS" | tail -1); echo "Mealybug DMG: $line"
[[ $line == "24 of 24 pixel-exact, 0 pixels differ" ]] || fail "Mealybug DMG"
line=$(nice $S cgb-pictures --jobs "$JOBS" | tail -1); echo "CGB-D pictures: $line"
[[ $line == "20 of 21 pixel-exact" ]] || fail "CGB-D pictures"
line=$(nice $S cgb-pictures --revision cgb_c --jobs "$JOBS" | tail -1); echo "CGB C pictures: $line"
[[ $line == "25 of 28 pixel-exact" ]] || fail "CGB C pictures"
pics=$(nice $S pictures) || fail "pictures: $pics"
[ -n "$pics" ] && ! grep -qv ": 0 pixels differ" <<< "$pics" || fail "pictures: $pics"
echo "pictures: all exact"

if [ ! -s "$SUITE/audio-ref.txt" ]; then
    nice "$PYTHON" "$REF/scripts/gambatte_audio.py" --write "$SUITE/audio-ref.part" > /dev/null \
        || fail "the reference's Gambatte audio"
    [ -s "$SUITE/audio-ref.part" ] || fail "the reference's Gambatte audio list is empty"
    mv "$SUITE/audio-ref.part" "$SUITE/audio-ref.txt"
fi
nice $S gambatte-audio --write "$OUT/audio.txt" | tail -1 || fail "Gambatte audio"
cmp -s <(sort "$OUT/audio.txt") <(sort "$SUITE/audio-ref.txt") || fail "Gambatte audio list"
echo "Gambatte audio: the reference's list exactly"

"$PYTHON" scripts/suite_jobs.py --out "$ROOT/$OUT/suite-jobs.jsonl" || fail "suite jobs"
nice target/release/gameboy-jobs "$OUT/suite-jobs.jsonl" --out "$OUT/suite-rust.jsonl" \
    --jobs "$JOBS" >"$OUT/suite-rust.log" 2>&1 || fail "gameboy-jobs"
if [ ! -s "$SUITE/suite-ref.jsonl" ]; then
    nice "$PYTHON" scripts/suite_ref.py "$OUT/suite-jobs.jsonl" --out "$SUITE/suite-ref.part" \
        --jobs "$JOBS" || fail "the reference's suite results"
    [ -s "$SUITE/suite-ref.part" ] || fail "the reference's suite results are empty"
    mv "$SUITE/suite-ref.part" "$SUITE/suite-ref.jsonl"
fi
python3 scripts/suite_compare.py "$SUITE/suite-ref.jsonl" "$OUT/suite-rust.jsonl" > "$OUT/suite.log" \
    || { grep -A2 '^DIFF' "$OUT/suite.log" | head -30; fail "rung 4"; }
echo "rung 4: $(tail -1 "$OUT/suite.log")"

if [ -n "${FAULTS:-}" ]; then
    # exit 1 is a known miss (docs/status.md names them); an unjudged fault is a failure
    T="--cases scripts/cases.tsv --cases scripts/cases-rung3.tsv --cases scripts/cases-rung5.tsv"
    T="$T --cases scripts/cases-rung6.tsv --cases scripts/cases-targeted.tsv"
    # shellcheck disable=SC2086
    python3 scripts/seeded_faults.py --jobs "$JOBS" $T | tee "$OUT/faults.log"
    grep -qE '^[0-9]+ of [0-9]+ faults caught$' "$OUT/faults.log" || fail "seeded faults"
fi
echo "LADDER PASSES"
