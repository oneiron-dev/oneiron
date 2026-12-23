#!/usr/bin/env bash
# setup.sh <work folder>: put the pinned verifier into <work folder>, once. check.py calls it; there is no need to run it by hand.
# It fetches (1) Anneal's own toolchain archive, held to its SHA-256, (2) Anneal's source at one commit, (3) the crates of
# its Cargo.lock, held to their checksums; puts the patches of fork/ on (2), which must make the commit pins.sh names; and
# builds two programs with the compiler of (1). 940 MB to fetch, 4 GB to keep.
# Exit 0: <work folder>/ready names the pins, and <work folder>/verifier.json names both commits and the programs they made. Exit 2: it could not be set up, and the last line says at which step.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
source "$here/pins.sh"
work=$(mkdir -p "$1" && cd "$1" && pwd)
[ "$(cat "$work/ready" 2>/dev/null)" = "$PINS" ] && exit 0
step=begin
trap 'code=$?; [ $code = 0 ] || { echo "price proof: NOT SET UP (step: $step)" >&2; exit 2; }' EXIT
# The archive is the slow part to fetch. One that was unpacked here before, whole and of the same pin, stays.
kept=no; if [ -d "$work/toolchain" ] && grep -qsF "$TOOLCHAIN_SHA256" "$work/toolchain.pin" "$work/ready"; then kept=yes; fi
rm -f "$work/ready" "$work/verifier.json"; [ $kept = yes ] || rm -rf "$work/toolchain" "$work/toolchain.pin"; rm -rf "$work/anneal" "$work/fork" "$work/bin" "$work/build" "$work/home"
mkdir -p "$work/toolchain" "$work/bin" "$work/build" "$work/home"

if [ $kept = no ]; then
  step="fetch the toolchain archive"; echo "== $step"
  curl --fail --location --silent --show-error --retry 3 --output "$work/toolchain.tar.zst" "$TOOLCHAIN_URL"
  echo "$TOOLCHAIN_SHA256  $work/toolchain.tar.zst" | sha256sum --check --quiet
  step="unpack the toolchain archive"; echo "== $step"
  "$here/box.sh" "$work" 'zstd -dc toolchain.tar.zst | tar -xf - -C toolchain'
  rm "$work/toolchain.tar.zst"
  echo "$TOOLCHAIN_SHA256" > "$work/toolchain.pin"
fi

step="fetch Anneal at $ANNEAL_COMMIT"; echo "== $step"
"$here/box.sh" --network "$work" "git init -q anneal && cd anneal && git fetch -q --depth 1 '$ANNEAL_URL' '$ANNEAL_COMMIT' &&
  git checkout -q --detach FETCH_HEAD && [ \"\$(git rev-parse HEAD)\" = '$ANNEAL_COMMIT' ]"
step="put the patches of the fork on it"; echo "== $step"
cp -r "$here/fork" "$work/fork"
"$here/box.sh" "$work" "cd anneal && git -c user.name='Anneal fork' -c user.email=anneal-fork@localhost am -q --keep-non-patch --committer-date-is-author-date ../fork/*.patch &&
  [ \"\$(git rev-parse HEAD)\" = '$FORK_COMMIT' ] && rm -rf .git ../fork"
step="fetch its crates"; echo "== $step"
"$here/box.sh" --network "$work" 'cd anneal && cargo fetch --quiet --locked'

# The capture links against the compiler itself, so it wants that compiler's own library folder; the other program does not.
step="build the capture"; echo "== $step"
"$here/box.sh" "$work" 'cd anneal && RUSTC_BOOTSTRAP=1 LD_LIBRARY_PATH=/box/toolchain/rust/lib CARGO_TARGET_DIR=/box/build/capture \
  RUSTFLAGS="-Lnative=/box/toolchain/rust/lib -Clink-arg=-Wl,-rpath,/box/toolchain/rust/lib" \
  cargo build --quiet --release --locked --offline -p anneal-rustc-capture && cp /box/build/capture/release/anneal-rustc-capture /box/bin/'
step="build the verifier"; echo "== $step"
"$here/box.sh" "$work" 'cd anneal && CARGO_TARGET_DIR=/box/build/verifier cargo build --quiet --release --locked --offline -p cargo-anneal &&
  cp /box/build/verifier/release/cargo-anneal /box/bin/'
rm -rf "$work/build" "$work/home/cargo" "$work/anneal"
hash() { sha256sum "$work/bin/$1" | cut -d' ' -f1; }
cat > "$work/verifier.json" <<JSON
{"upstream": "$ANNEAL_URL", "upstream_commit": "$ANNEAL_COMMIT", "fork_commit": "$FORK_COMMIT",
 "capture_binary_sha256": "$(hash anneal-rustc-capture)", "command_sha256": "$(hash cargo-anneal)"}
JSON
echo "$PINS" > "$work/ready"
echo "== set up: $(du -sh "$work" | cut -f1)"
