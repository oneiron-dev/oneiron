#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
unset CDPATH
if [[ $# -lt 1 || $# -gt 2 ]]; then echo "usage: $0 MODEL.gguf|--fixture [binary]" >&2; exit 2; fi
model=$1
if [[ $model != --fixture && $model != /* ]]; then model=$PWD/$model; fi
bin=${2:-}
if [[ -n $bin && $bin != /* ]]; then bin=$PWD/$bin; fi
report=${SPECIMEN_REPORT:-$PWD/SPECIMEN-REPORT.json}
if [[ $report != /* ]]; then report=$PWD/$report; fi
cd "$(dirname "$0")"
export CARGO_BUILD_JOBS=4 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
export CARGO_TARGET_DIR="$PWD/target"
if [[ -z $bin ]]; then
    bin=$PWD/target/evidence/neon-decode
    if [[ ! -x $bin ]]; then
        cargo build --offline --locked --release --no-default-features \
          --features mini,lean,keepsake,room-turn,metal --bin neon-decode
        bin=$PWD/target/release/neon-decode
    fi
fi
[[ -x $bin ]] || { echo "missing executable: $bin" >&2; exit 1; }
mkdir -p "$(dirname "$report")"
source oracle/prepare.sh
prepare_oracle
# Do not overwrite the measured executable with the helper's feature graph.
cargo build --locked --offline --release --example specimen --no-default-features --features keepsake
target/release/examples/specimen "$model" "$bin" "$report"
