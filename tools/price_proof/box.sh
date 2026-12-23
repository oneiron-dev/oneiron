#!/usr/bin/env bash
# box.sh [--network] <work folder> '<command>': run a shell command in a box. Anneal is a stranger's program, so it sees the
# system's programs, this work folder (as /box) and nothing else: no home, no key, no login, an empty environment, and the
# network only when --network is given (setup.sh, to fetch). Needs bubblewrap. Exit: the command's own.
set -euo pipefail
net=(); if [ "$1" = --network ]; then net=(--share-net); shift; fi
work=$1 command=$2
command -v bwrap >/dev/null || { echo "price proof: bubblewrap (bwrap) is not installed" >&2; exit 2; }
root=()
for d in bin sbin lib lib64; do
  if [ -L "/$d" ]; then root+=(--symlink "$(readlink "/$d")" "/$d"); elif [ -d "/$d" ]; then root+=(--ro-bind "/$d" "/$d"); fi
done
for f in ssl ca-certificates pki resolv.conf hosts nsswitch.conf ld.so.cache ld.so.conf alternatives; do
  root+=(--ro-bind-try "/etc/$f" "/etc/$f")
done
exec bwrap --die-with-parent --new-session --unshare-all "${net[@]}" --ro-bind /usr /usr "${root[@]}" --dev /dev --proc /proc \
  --tmpfs /run --ro-bind-try /run/systemd/resolve /run/systemd/resolve --tmpfs /tmp --tmpfs /var --bind "$work" /box --chdir /box --clearenv \
  --setenv PATH /box/bin:/box/toolchain/rust/bin:/usr/bin:/bin --setenv HOME /box/home --setenv CARGO_HOME /box/home/cargo \
  --setenv XDG_CACHE_HOME /box/home/cache --setenv CARGO_INCREMENTAL 0 --setenv LANG C.UTF-8 /bin/bash -c "$command"
