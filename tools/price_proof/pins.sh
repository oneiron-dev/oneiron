# What the proofs are checked with, pinned. Change a pin or a patch only together with a run of check.py that passes, with
# --faults too: job.sh runs both by itself when this file or fork/ changes.
#
# Anneal (https://github.com/google/anneal, Google; taken here under the Apache License, Version 2.0) at its head of
# 22 Dec 2026, with the patches of fork/ on it. FORK_COMMIT is the commit those patches make: setup.sh builds it from them
# and stops when the result is another one, so this file names the exact source of the verifier.
ANNEAL_URL=https://github.com/google/anneal
ANNEAL_COMMIT=67c96c46aa870c93d8bb0d4df4c82c163db879af
FORK_COMMIT=3271719cf1c85ee5730dc9a7789bfcfa999d080b
# The archive that a release publishes: Lean 4.35.0 with its checkers, and the nightly compiler the capture is a part of.
TOOLCHAIN_URL=https://github.com/google/anneal/releases/download/anneal-toolchain-30f745ebcf00-1f7a3997b2e7f11c/anneal-toolchain-linux-x86_64.tar.zst
TOOLCHAIN_SHA256=1f7a3997b2e7f11c714de8eec62beb58b4dc035dd7bfa9cfe1bfd5e8e300e37e
PINS="$ANNEAL_COMMIT $FORK_COMMIT $TOOLCHAIN_SHA256"
