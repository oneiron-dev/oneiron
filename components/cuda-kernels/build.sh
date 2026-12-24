#!/usr/bin/env bash
# build.sh: the ONE entry that builds the kernel crate to PTX. Run it from anywhere: it works in the crate's folder.
#
#   ONEIRON_CUDA_RUST_HOME=<the toolchain's folder> bash components/cuda-kernels/build.sh
#
# The setting ONEIRON_CUDA_RUST_HOME names the folder of the house's fork of NVIDIA's CUDA Rust at 42786cc8aaf8,
# the folder that holds repo/cuda-core, repo/cuda-oxide/crates/cuda-device and
# repo/cuda-oxide/crates/cuda-host. Unset or empty, it is its default: the folder on the first line of code below, the
# one place of the kernel crate's files that names a folder of a machine.
#
# It checks that the three crate folders stand under it, and only then points the link .cuda-rust in the crate's
# folder at it (made again when it points elsewhere; never committed, see .gitignore) and runs
#   cargo-oxide-boxed build --arch sm_89
# in the crate's folder. The three path dependencies of Cargo.toml go through that link, so the manifest names no
# absolute path. cargo-oxide-boxed (the house's cargo box for this toolchain) chooses the target folder and writes the
# PTX to <target>/ptx/ (with CARGO_TARGET_DIR set, <target> is $CARGO_TARGET_DIR/cuda-oxide), one for each program of
# the crate (src/main.rs is fused_cross_entropy, each src/bin/<kernel>.rs is one more); the tree keeps each as
# built/<kernel>.rust.sm_89.ptx.
#
# Exit: cargo-oxide-boxed's own. 2, before any cargo call, when the setting names no folder of that toolchain: one
# line on stderr names the setting, the folder it looked in and what is missing there.
set -euo pipefail
unset CDPATH

home=${ONEIRON_CUDA_RUST_HOME:-/opt/cuda-rust-42786cc8aaf8}
setting=ONEIRON_CUDA_RUST_HOME
[ -n "${ONEIRON_CUDA_RUST_HOME:-}" ] || setting="ONEIRON_CUDA_RUST_HOME (unset or empty, so its default)"
no_toolchain() { # no_toolchain <what the folder lacks>
  echo "build.sh: $setting names no toolchain of cuda-rust at 42786cc8aaf8: the folder $home $1" >&2
  exit 2
}
[ -d "$home" ] || no_toolchain "is missing"
for crate in repo/cuda-core repo/cuda-oxide/crates/cuda-device repo/cuda-oxide/crates/cuda-host; do
  [ -d "$home/$crate" ] || no_toolchain "holds no $crate"
done

kernel_crate=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
toolchain=$(cd -- "$home" && pwd) # absolute: the link is read from the crate's folder
link=$kernel_crate/.cuda-rust
if [ "$(readlink -- "$link" || true)" != "$toolchain" ]; then
  if [ -e "$link" ] && [ ! -L "$link" ]; then
    echo "build.sh: $link is a file or folder of its own, not the link to the toolchain: move it away" >&2
    exit 2
  fi
  ln -sfn -- "$toolchain" "$link"
fi

cd -- "$kernel_crate"
exec cargo-oxide-boxed build --arch sm_89
