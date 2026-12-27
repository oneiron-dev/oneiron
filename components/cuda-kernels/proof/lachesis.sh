#!/bin/sh
# Run the copy in the accepted base, passing the immutable staged tree as $1.
set -eu
: "${LACHESIS_HOME:?trusted side-by-side proof workspace required}"
: "${1:?usage: lachesis.sh STAGED_TREE}"
exec python3 -IB "$LACHESIS_HOME/engine-lachesis/check.py" "$1"
