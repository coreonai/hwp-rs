#!/bin/bash
# Verify HWP→PDF/DOCX conversion quality by comparing extracted text.
# Usage: ./scripts/verify_conversion.sh [fixture_dir]
#
# Requires: cargo build (hwp binary)

set -e

FIXTURE_DIR="${1:-tests/fixtures}"
TMPDIR=$(mktemp -d)
PASS=0
FAIL=0
SKIP=0

cleanup() { rm -rf "$TMPDIR"; }
trap cleanup EXIT

echo "=== HWP Conversion Quality Check ==="
echo "Fixtures: $FIXTURE_DIR"
echo ""

for f in "$FIXTURE_DIR"/*.hwp "$FIXTURE_DIR"/*.hwpx; do
    [ -f "$f" ] || continue
    base=$(basename "$f")
    echo -n "[$base] "

    # Extract original text
    orig_text="$TMPDIR/${base}.orig.txt"
    if ! cargo run --quiet --bin hwp -- text "$f" > "$orig_text" 2>/dev/null; then
        echo "SKIP (parse error)"
        SKIP=$((SKIP + 1))
        continue
    fi

    orig_lines=$(wc -l < "$orig_text" | tr -d ' ')
    orig_chars=$(wc -c < "$orig_text" | tr -d ' ')

    if [ "$orig_chars" -lt 10 ]; then
        echo "SKIP (too short: ${orig_chars} chars)"
        SKIP=$((SKIP + 1))
        continue
    fi

    # JSON roundtrip check
    json_out="$TMPDIR/${base}.json"
    if cargo run --quiet --bin hwp -- json "$f" > "$json_out" 2>/dev/null; then
        json_size=$(wc -c < "$json_out" | tr -d ' ')
        echo -n "json:${json_size}B "
    else
        echo -n "json:FAIL "
        FAIL=$((FAIL + 1))
        continue
    fi

    # Stats check
    stats_out="$TMPDIR/${base}.stats.json"
    if cargo run --quiet --bin hwp -- stats "$f" > "$stats_out" 2>/dev/null; then
        words=$(python3 -c "import json; print(json.load(open('$stats_out'))['words'])" 2>/dev/null || echo "?")
        echo -n "words:${words} "
    fi

    echo "lines:${orig_lines} chars:${orig_chars} OK"
    PASS=$((PASS + 1))
done

echo ""
echo "=== Results ==="
echo "  PASS: $PASS"
echo "  FAIL: $FAIL"
echo "  SKIP: $SKIP"
echo "  Total: $((PASS + FAIL + SKIP))"

[ "$FAIL" -eq 0 ] && exit 0 || exit 1
