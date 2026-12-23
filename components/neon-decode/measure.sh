#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Fleet only. The executable, the tests and this measurement use no Python. The last
# step checks the record folder with check_no_home_paths.py (python3, standard library only).
set -euo pipefail
unset CDPATH
cd "$(dirname "$0")"
source ./record_paths.sh
export CARGO_BUILD_JOBS=4 RUST_TEST_THREADS=1 RAYON_NUM_THREADS=2
export LC_ALL=C CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
export CARGO_TARGET_DIR="$PWD/target"
unset CARGO_ENCODED_RUSTFLAGS CARGO_PROFILE_RELEASE_OPT_LEVEL CARGO_PROFILE_RELEASE_STRIP CARGO_PROFILE_RELEASE_HOT_STRIP
export RUSTFLAGS="--remap-path-prefix=$PWD=/src --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$HOME=/builder"
tools=(cargo rustc cargo-deny cargo-bloat jq cc ar size python3)
case $(uname -s) in
  Darwin) tools+=(clang++ otool shasum);;
  Linux) tools+=(readelf sha256sum ps);;
esac
for tool in "${tools[@]}"; do
  command -v "$tool" >/dev/null || { echo "missing tool: $tool" >&2; exit 1; }
done
case $(uname -s) in
  Darwin) digest() { shasum -a 256 "$@"; }; sections() { (cd "$(dirname "$1")" && size -m "$(basename "$1")"); }; libs() { otool_by_name "$1"; };;
  Linux) digest() { sha256sum "$@"; }; sections() { (cd "$(dirname "$1")" && size -A -d "$(basename "$1")"); }; libs() { readelf -d "$1" | awk '/NEEDED/'; };;
  *) echo 'Need Linux or Darwin' >&2; exit 1;;
esac
report=target/evidence
mkdir -p "$report"
record_paths_init "$report"
rm -f "$report"/RELEASE-RECORD*.json "$report/neon-decode" "$report/neon-decode-hot3"
digest -c PACKAGE.sha256 | tee "$report/package-check.log"
digest PACKAGE.sha256 | tee "$report/package-id.txt"
# Byte-for-byte registry stanzas from seam-v2; only local path nodes can differ.
awk '/^\[\[package\]\]$/ { if (external) printf "%s", block; block=""; external=0 }
     /^source = / { external=1 } { block=block $0 "\n" }
     END { if (external) printf "%s", block }' Cargo.lock > "$report/external.lock"
[[ $(digest "$report/external.lock" | awk '{print $1}') == a12a1907662f5bee8ab643f8783991fedc993ead2d63657456dc4f5f9a7b679d ]]
cp Cargo.lock "$report/"
{ rustc -Vv; cargo -V; cargo bloat --version; cargo deny --version; digest Cargo.lock; } > "$report/toolchain.txt"
cargo deny --offline --locked check licenses bans sources 2>&1 | redact_paths | tee "$report/deny.log"
cargo metadata --locked --offline --format-version 1 --all-features --filter-platform "$(rustc -vV | awk '/^host:/ {print $2}')" |
 jq -r '. as $graph | .resolve.nodes[] as $node | $graph.packages[] | select(.id==$node.id) | [.name,.version,.license,($node.features | join(","))] | @tsv' |
 sort > "$report/licenses-features.tsv"
if awk -F '\t' '$4 ~ /(^|,)(http|https|rustls-tls|onig|cpp|esaxx_fast|network|net)(,|$)/{print; bad=1} END{exit !bad}' "$report/licenses-features.tsv"; then
  echo 'Refusing network / native tokenizer features' >&2; exit 1
fi
echo 'PASS: seam-v2 external lock, deny and feature checks'
source oracle/prepare.sh
prepare_oracle
run_tests() {
    local suite=$1; shift
    cargo test --frozen --offline "$@" 2>&1 | redact_paths | tee "$report/$suite.log"
    grep -Eq 'test result: ok\. [1-9][0-9]* passed;' "$report/$suite.log"
}
run_tests bare -p neon-decode --no-default-features
# Only the root package gets --all-features. Enabling every feature of the
# Metal member would explicitly select its cpu-oracle even on macOS.
run_tests all-features -p neon-decode --all-features
run_tests keepsake-math -p neon-decode-keepsake-math
run_tests keepsake -p neon-decode --features keepsake --test keepsake -- --nocapture
model=${SPECIMEN_GGUF:---fixture}
if [[ $model == --fixture && -f sample/model.gguf ]]; then model=sample/model.gguf; fi
if [[ $model != --fixture ]]; then
    SPECIMEN_GGUF="$model" run_tests official -p neon-decode --features keepsake --test keepsake \
        official_moon_wire -- --ignored --exact --nocapture
fi
run_tests room-turn -p neon-decode-room-turn
run_tests bridge -p neon-metal-3abc
cc -std=c99 -Wall -Wextra -Werror -pedantic -ffp-contract=off -Imetal -O2 \
    metal/neon_metal_v21_oracle.c metal/nm3b_oracle.c metal/nm3c_oracle.c \
    metal/neon_3abc_cpu_oracle.c tests/support/test_bridge.c -lm -o target/cpu-check
target/cpu-check | tee "$report/c99.log"
gate() {
  local pair=$1 suite=$2 test=$3 log=$4
  cargo test --frozen --offline --release --no-default-features --features "$pair" \
    --test "$suite" "$test" -- --ignored --exact --nocapture | redact_paths | tee "$report/$log"
  grep -q 'test result: ok. 1 passed;' "$report/$log"
}
if [[ -n ${NEON_QWEN3_TOKENIZER:-}${NEON_QWEN35_TOKENIZER:-}${NEON_GEMMA4_TOKENIZER:-}${NEON_QWEN3_TEMPLATE:-}${NEON_QWEN35_TEMPLATE:-}${NEON_GEMMA4_TEMPLATE:-} ]]; then
  : "${NEON_QWEN3_TOKENIZER:?}" "${NEON_QWEN3_TEMPLATE:?}" "${NEON_QWEN35_TOKENIZER:?}" \
    "${NEON_QWEN35_TEMPLATE:?}" "${NEON_GEMMA4_TOKENIZER:?}" "${NEON_GEMMA4_TEMPLATE:?}"
  gate lean,hf corpus_gate lean_vs_hf_corpus_gate lean,hf.corpus.gates.txt
  for pair in mini,hf mini,lean; do
    export NEON_RENDERER=${pair%,*} NEON_TOKENIZER=${pair#*,}
    gate "$pair" worker stock_prompt_gates "$pair.prompt.gates.txt"
  done
  for pair in lean,hf mini,lean; do
    gate "$pair" worker decode_and_stream_gates "$pair.decode.gates.txt"
  done
  unset NEON_RENDERER NEON_TOKENIZER
  echo 'PASS: external chat parity gates' | tee "$report/chat-gates.txt"
else
  echo 'SKIPPED: external chat parity gates (six pinned asset variables unset)' | tee "$report/chat-gates.txt"
fi
gate mini,lean worker fleet_supervisor supervisor.txt

whole=mini,lean,keepsake,room-turn,metal
linux_rel=mini,lean,keepsake,room-turn
if [[ $(uname -s) == Darwin ]]; then
    rel_features=$whole
    rel_label=$whole
    hot_label="whole-hot3"
    opt3_label="whole-opt3"
    labels=(bare "mini,lean" "mini,lean,keepsake" "$linux_rel" "$whole" "$hot_label" "$opt3_label")
else
    rel_features=$linux_rel
    rel_label=$linux_rel
    hot_label="linux-hot3"
    opt3_label="linux-opt3"
    labels=(bare "mini,lean" "mini,lean,keepsake" "$linux_rel" "$hot_label" "$opt3_label" "$whole")
fi

printf '%s\n' '{"pages":8}' > "$report/identity-config.json"
printf 'build\tbytes\tdelta_vs_bare\tdelta_vs_previous\tsha256\n' > "$report/sizes.tsv"
for label in "${labels[@]}"; do
    feature=$label
    level=z
    dir=$PWD/target
    profile_args=(--release)
    profile_subdir=release
    if [[ $label == "$hot_label" ]]; then
        feature=$rel_features
        level=hot3
        dir=$PWD/target/hot3
        profile_args=(--profile release-hot)
        profile_subdir=release-hot
    elif [[ $label == "$opt3_label" ]]; then
        feature=$rel_features
        level=3
        dir=$PWD/target/opt3
    fi
    flags=(--no-default-features --bin neon-decode)
    if [[ $feature != bare ]]; then flags+=(--features "$feature"); fi
    if [[ $level == hot3 ]]; then
        CARGO_TARGET_DIR="$dir" cargo build --frozen --offline "${profile_args[@]}" "${flags[@]}"
    else
        CARGO_PROFILE_RELEASE_OPT_LEVEL=$level CARGO_TARGET_DIR="$dir" \
            cargo build --frozen --offline "${profile_args[@]}" "${flags[@]}"
    fi
    file=$dir/$profile_subdir/neon-decode
    bytes=$(wc -c < "$file" | tr -d '[:space:]')
    if [[ $label == bare ]]; then base=$bytes; previous=$bytes; fi
    hash=$(digest "$file" | awk '{print $1}')
    printf '%s\t%s\t%s\t%s\t%s\n' "$label" "$bytes" "$((bytes-base))" "$((bytes-previous))" "$hash" | tee -a "$report/sizes.tsv"
    previous=$bytes
    "$file" observe "$report/identity-config.json" > "$report/$label.identity.json"
    jq -e --arg feature "$feature" --arg hash "$hash" '
        .features == $feature and (.runtime | contains("/" + $feature + "/")) and
        (.runtime | endswith("/exe-sha256:" + $hash))' "$report/$label.identity.json" >/dev/null
    sections "$file" > "$report/$label.sections.txt"
    libs "$file" > "$report/$label.libraries.txt"
    # Isolate the symbol-bearing companion. Only the stripped binary above
    # contributes to the size and release record.
    if [[ $level == hot3 ]]; then
        if cargo bloat --help 2>&1 | grep -q -- '--profile' &&
            CARGO_TARGET_DIR="$PWD/target/attribution-hot3" \
                CARGO_PROFILE_RELEASE_STRIP=false CARGO_PROFILE_RELEASE_HOT_STRIP=false \
                cargo bloat --profile release-hot "${flags[@]}" \
                --crates -n 0 --message-format json > "$report/$label.crates.json" 2>/dev/null &&
            jq -e '.crates | length > 0' "$report/$label.crates.json" >/dev/null 2>&1; then
            jq -r '.crates[] | [.name,.size] | @tsv' "$report/$label.crates.json" > "$report/$label.crates.tsv"
        else
            printf 'note\t%s\n' "cargo-bloat --profile unavailable; see sections.txt and sizes.tsv" > "$report/$label.crates.tsv"
        fi
    else
        CARGO_TARGET_DIR="$PWD/target/attribution-$level" CARGO_PROFILE_RELEASE_STRIP=false \
            CARGO_PROFILE_RELEASE_OPT_LEVEL=$level cargo bloat --release "${flags[@]}" \
            --crates -n 0 --message-format json > "$report/$label.crates.json"
        jq -e '.crates | length > 0' "$report/$label.crates.json" >/dev/null
        jq -r '.crates[] | [.name,.size] | @tsv' "$report/$label.crates.json" > "$report/$label.crates.tsv"
    fi
    if [[ $label == "$rel_label" ]]; then
        "$file" self-check-room-turn | redact_paths | tee "$report/self-check-room-turn.txt"
        cp "$file" "$report/neon-decode"
        if [[ $(uname -s) == Darwin ]]; then
            [[ $bytes -le 2500000 ]]
        fi
    fi
    if [[ $label == "$hot_label" ]]; then
        cp "$file" "$report/neon-decode-hot3"
        if [[ $(uname -s) == Darwin ]]; then
            [[ $bytes -le 2500000 ]]
        fi
    fi
    if [[ $label == "$whole" ]]; then
        "$file" self-check-metal | redact_paths | tee "$report/self-check-metal.txt"
        if [[ $(uname -s) == Darwin ]]; then
            grep -q 'metal_live=true' "$report/self-check-metal.txt"
        else
            grep -q 'metal_live=false' "$report/self-check-metal.txt"
        fi
    fi
done

{
  printf '# Release size probe\n\nStripped on-disk bytes; deltas relative to bare and previous row. Includes `z`, `hot3` (`opt-level=3` only on `neon-decode-keepsake-math`, `z` elsewhere), and full `opt-level=3`.\n\n```\n'
  cat "$report/toolchain.txt" "$report/sizes.tsv"
  printf '```\n\nSections: native size. Crates: estimated symbol attribution on an unstripped companion; not additive on-disk bytes.\n'
  for label in "${labels[@]}"; do
    prefix=$report/$label
    section=$prefix.sections.txt
    printf '\n## %s\n\n```\n' "${prefix##*/}"
    cat "$section" "$prefix.libraries.txt" "$prefix.crates.tsv"
    printf '```\n'
  done
} > "$report/SIZE.md"

printf 'opt_level\tbytes\tmedian_tok_s\tmodel_sha256\tofficial_sample\n' > "$report/trade.tsv"
printf 'opt_level\tbytes\tparams\tmedian_tok_s\tmodel_sha256\n' > "$report/trade-30m.tsv"
for level in z hot3 3; do
    case "$level" in
        z)    binary=$report/neon-decode; label=$rel_label;;
        hot3) binary=$report/neon-decode-hot3; label=$hot_label;;
        3)    binary=target/opt3/release/neon-decode; label=$opt3_label;;
    esac
    result=$report/specimen-$level.json
    SPECIMEN_REPORT="$result" bash run_specimen.sh "$model" "$binary"
    bytes=$(awk -v name="$label" '$1==name {print $2}' "$report/sizes.tsv")
    hash=$(digest "$binary" | awk '{print $1}')
    jq -e --arg h "$hash" --arg f "$rel_features" '.pins.kernel_sha256==$h and .pins.features==$f and .speed.tok_s>0' "$result" >/dev/null
    if [[ $(uname -s) == Linux ]]; then
        jq -e --arg h "$hash" '.linux_sealed_memfd_execveat.ok==true and .linux_sealed_memfd_execveat.exe_sha256==$h' "$result" >/dev/null
    fi
    jq -r --arg opt "$level" --arg b "$bytes" '[$opt,$b,.speed.tok_s,.sha256,.official_sample]|@tsv' "$result" | tee -a "$report/trade.tsv"

    res30=$report/bench30m-$level.json
    target/release/examples/specimen --bench-30m "$binary" "$res30"
    jq -e --arg h "$hash" '.pins.kernel_sha256==$h and .params==31049216 and .tok_s>0' "$res30" >/dev/null
    jq -r --arg opt "$level" --arg b "$bytes" '[$opt,$b,.params,.tok_s,.sha256]|@tsv' "$res30" | tee -a "$report/trade-30m.tsv"
done
jq -es '.[0].sha256==.[1].sha256 and .[0].sha256==.[2].sha256 and .[0].moon.token_ids==.[1].moon.token_ids and .[0].moon.token_ids==.[2].moon.token_ids' \
    "$report"/specimen-{z,hot3,3}.json >/dev/null
jq -es '.[0].sha256==.[1].sha256 and .[0].sha256==.[2].sha256 and .[0].token_ids==.[1].token_ids and .[0].token_ids==.[2].token_ids' \
    "$report"/bench30m-{z,hot3,3}.json >/dev/null
cp "$report/specimen-z.json" "$report/SPECIMEN-REPORT.json"
{
  printf '\n## Release binary (%s): 0.6M specimen wire speed, median of 7 warm calls (prefill + EOS)\n\n```\n' "$rel_features"
  cat "$report/trade.tsv"
  printf '```\n\n## Release binary (%s): 31.05M synthetic F32 Llama wire speed, median of 5 warm calls (16 greedy tokens + prefill)\n\n```\n' "$rel_features"
  cat "$report/trade-30m.tsv"
  printf '```\n'
} >> "$report/SIZE.md"

if [[ $(uname -s) == Linux ]]; then
    fence_dir=$(mktemp -d "${TMPDIR:-/tmp}/neon-fence.XXXXXX")
    chmod 0700 "$fence_dir"
    trap 'rm -rf "$fence_dir"' EXIT
    fence_model=$model
    if [[ $fence_model == --fixture ]]; then
        fence_model="$fence_dir/fixture.gguf"
        target/release/examples/specimen --dump-fixture "$fence_model"
    fi
    printf '{"pages":2,"model_fd":0,"input_encoding":"text_json"}\n' > "$fence_dir/cfg.json"
    if command -v strace >/dev/null; then
        # Raw traces stay in the private folder; the record keeps copies with the paths redacted.
        strace -f -e trace=all -o "$fence_dir/observe.strace" \
            "$report/neon-decode" observe "$fence_dir/cfg.json" < "$fence_model" > "$fence_dir/pins.json"
        jq --slurpfile p "$fence_dir/pins.json" '. + {pins: $p[0]}' "$fence_dir/cfg.json" > "$fence_dir/cfg-pinned.json"
        strace -f -e trace=all -o "$fence_dir/serve.strace" \
            "$report/neon-decode" serve "$fence_dir/cfg-pinned.json" "$fence_dir/sock" < "$fence_model" > "$fence_dir/ready.out" 2> "$fence_dir/serve.err" &
        spid=$!
        ready=0
        for _ in $(seq 1 300); do
            if grep -qx ready "$fence_dir/ready.out" 2>/dev/null; then ready=1; break; fi
            sleep 0.05
        done
        if [[ $ready -ne 1 ]]; then
            kill "$spid" 2>/dev/null || true
            wait "$spid" 2>/dev/null || true
            cat "$fence_dir/serve.err" >&2
            echo "strace serve did not become ready" >&2
            exit 1
        fi
        target/release/examples/specimen --fence-client "$report/neon-decode" "$fence_dir/cfg-pinned.json" "$fence_dir/sock"
        wait "$spid"
        redact_paths < "$fence_dir/observe.strace" > "$report/fence-observe.strace"
        redact_paths < "$fence_dir/serve.strace" > "$report/fence-serve.strace"
        extract_syscalls() {
            awk '
                {
                    s = $0
                    sub(/^[0-9]+[[:space:]]+/, "", s)
                    if (match(s, /^[a-zA-Z0-9_]+\(/)) {
                        print substr(s, 1, RLENGTH - 1)
                    }
                }
            ' "$1" | sort | uniq -c | sort -k2,2
        }
        extract_paths() {
            awk '
                {
                    s = $0
                    sub(/^[0-9]+[[:space:]]+/, "", s)
                    if (!match(s, /^(open|openat|openat2|stat|lstat|newfstatat|statx|access|faccessat|faccessat2|readlink|readlinkat|bind|connect|unlink|unlinkat|chmod|fchmodat|mkdir|mkdirat)\(/)) next
                    sc = substr(s, 1, RLENGTH - 1)
                    line = substr(s, RLENGTH + 1)
                    while (match(line, /"([^"\\]|\\.)*"/)) {
                        p = substr(line, RSTART + 1, RLENGTH - 2)
                        if (p ~ /^\// || p ~ /^<(run|package|home)>\// || p ~ /\.json$/ || p ~ /sock/) print sc "\t" p
                        line = substr(line, RSTART + RLENGTH)
                    }
                }
            ' "$1" | sort -u
        }
        # The report reads the raw traces, so an access below the home, the package or the record
        # folder is listed (as <home>/..., <package>/..., <run>/...) and never dropped; it is
        # redacted on its way into the record.
        {
            printf '# Linux fence measurement (`strace -f -e trace=all`)\n\n'
            printf 'binary: %s\nfeatures: %s\nsha256: %s\n' "$report/neon-decode" "$rel_features" "$(digest "$report/neon-decode" | awk '{print $1}')"
            printf 'workload: observe(model_fd=0) and serve(model_fd=0) across hello, probe(qualify), 1 generate(moon, 19 tokens), drain, shutdown\n\n'
            printf '## Union syscalls (observe U serve)\n'
            awk '
                {
                    s = $0
                    sub(/^[0-9]+[[:space:]]+/, "", s)
                    if (match(s, /^[a-zA-Z0-9_]+\(/)) print substr(s, 1, RLENGTH - 1)
                }
            ' "$fence_dir/observe.strace" "$fence_dir/serve.strace" | sort -u | paste -sd, -
            printf '\n## observe syscalls (count name)\n'
            extract_syscalls "$fence_dir/observe.strace"
            printf '\n## observe paths (syscall\tpath)\n'
            extract_paths "$fence_dir/observe.strace"
            printf '\n## serve syscalls (count name)\n'
            extract_syscalls "$fence_dir/serve.strace"
            printf '\n## serve paths (syscall\tpath)\n'
            extract_paths "$fence_dir/serve.strace"
        } | redact_paths > "$report/LINUX-FENCE-SYSCALLS.txt"
    else
        printf 'strace not installed on builder host; raw fence trace skipped\n' > "$report/LINUX-FENCE-SYSCALLS.txt"
    fi
    rm -rf "$fence_dir"
    trap - EXIT
fi

cmp Cargo.lock "$report/Cargo.lock"
digest -c PACKAGE.sha256 >/dev/null
host=$(rustc -vV | awk '/^host:/ {print $2}')
os=$(uname -s | tr '[:upper:]' '[:lower:]')
seal=$(digest PACKAGE.sha256 | awk '{print $1}')

hash=$(digest "$report/neon-decode" | awk '{print $1}')
[[ $hash == "$(awk -v name="$rel_label" '$1==name {print $5}' "$report/sizes.tsv")" ]]
jq --arg host "$host" --arg hash "$hash" --arg seal "$seal" \
    --argjson bytes "$(wc -c < "$report/neon-decode" | tr -d '[:space:]')" '
    {executable:"neon-decode", target:$host, sha256:$hash, bytes:$bytes, package_sha256:$seal,
     version:.hello.versions["neon-decode"], features:.pins.features, kernel_sha256:.pins.kernel_sha256,
     library_version:.pins.library_version, runtime:.pins.runtime, backend:.pins.backend, opt_level:"z",
     specimen_sha256:.sha256, official_sample:.official_sample}' \
    "$report/SPECIMEN-REPORT.json" > "$report/RELEASE-RECORD.json"
cp "$report/RELEASE-RECORD.json" "$report/RELEASE-RECORD-$os.json"

hash_hot=$(digest "$report/neon-decode-hot3" | awk '{print $1}')
[[ $hash_hot == "$(awk -v name="$hot_label" '$1==name {print $5}' "$report/sizes.tsv")" ]]
jq --arg host "$host" --arg hash "$hash_hot" --arg seal "$seal" \
    --argjson bytes "$(wc -c < "$report/neon-decode-hot3" | tr -d '[:space:]')" '
    {executable:"neon-decode-hot3", target:$host, sha256:$hash, bytes:$bytes, package_sha256:$seal,
     version:.hello.versions["neon-decode"], features:.pins.features, kernel_sha256:.pins.kernel_sha256,
     library_version:.pins.library_version, runtime:.pins.runtime, backend:.pins.backend, opt_level:"hot3",
     specimen_sha256:.sha256, official_sample:.official_sample}' \
    "$report/specimen-hot3.json" > "$report/RELEASE-RECORD-hot3-$os.json"

cat "$report/sizes.tsv" "$report/trade.tsv" "$report/trade-30m.tsv" "$report/RELEASE-RECORD.json" "$report/RELEASE-RECORD-hot3-$os.json" "$report/package-id.txt"
# Hand-in check: no record in the folder names a home directory.
check_record_folder "$report"
