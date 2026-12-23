# What the proof is checked with, pinned. Change a pin only together with a run of check.sh that passes.
# Anneal (https://github.com/google/anneal, Google; BSD-2-Clause, Apache-2.0 or MIT) at its head of 22 Dec 2026: the release
# before it (0.2.0-alpha.19) does not take these functions.
ANNEAL_URL=https://github.com/google/anneal
ANNEAL_COMMIT=67c96c46aa870c93d8bb0d4df4c82c163db879af
# The archive that release publishes: Lean 4.35.0 with its checkers, and the nightly compiler the capture is a part of.
TOOLCHAIN_URL=https://github.com/google/anneal/releases/download/anneal-toolchain-30f745ebcf00-1f7a3997b2e7f11c/anneal-toolchain-linux-x86_64.tar.zst
TOOLCHAIN_SHA256=1f7a3997b2e7f11c714de8eec62beb58b4dc035dd7bfa9cfe1bfd5e8e300e37e
PINS="$ANNEAL_COMMIT $TOOLCHAIN_SHA256"
