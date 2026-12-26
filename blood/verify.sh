#!/usr/bin/env bash
# Run in blood/ with the path to the Rust botd-mem executable.
set -euo pipefail
rust=${1:?provide the Rust botd-mem executable}
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
rev=c23ababb479aecbd4fc5ec76bec06b9ac4e40392
curl -fsSL --retry 2 --retry-max-time 30 --connect-timeout 5 --max-time 15 \
  "https://raw.githubusercontent.com/odonckers/botd/$rev/docs/specs/fixtures/memory/v1/exchanges.json" \
  -o "$work/exchanges.json"
blood build -o "$work/memd"
ln -s memd "$work/botd-mem"
python3 replay.py "$work/exchanges.json" "$rust"
python3 replay.py "$work/exchanges.json" "$work/memd" --preview
python3 -B paths_test.py "$rust" "$work/memd"
python3 -B order_test.py "$rust" "$work/memd"
python3 -B ranking_test.py "$rust" "$work/memd"
python3 -B protocol_test.py "$rust" "$work/memd"
python3 -B framing_test.py "$work/memd"
python3 -B deadline_test.py "$work/memd"
python3 -B access_test.py "$work/memd"
python3 -B ownership_test.py "$work/memd"
python3 -B duplicate_test.py "$rust" "$work/memd"
python3 -B transfer_test.py "$rust" "$work/memd"
python3 -B citation_test.py "$rust" "$work/memd"
python3 -B pin_test.py "$rust" "$work/memd"
python3 -B damage_test.py "$work/memd" "$rust"
python3 -B recovery.py "$work/memd" "$work/botd-mem" "$rust"
if [[ -n ${MEMLIB_CLIENT:-} ]]; then
  python3 replay.py "$work/exchanges.json" "$rust" --client "$MEMLIB_CLIENT"
  python3 replay.py "$work/exchanges.json" "$work/memd" --preview --client "$MEMLIB_CLIENT"
fi
