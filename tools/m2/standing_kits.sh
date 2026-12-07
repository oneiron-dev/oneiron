#!/usr/bin/env bash
# standing_kits.sh: EACH STANDING VAULT HAS A RECOVERY KIT KEPT OFF ITS HOSTS (row standing-vaults-kit; M2-01 of the batch read
# of M2, as the page ruled it). Run it on the machine that keeps the kits, which holds no standing vault. Its folder
# ~/.config/oneiron/recovery-kits (mode 0700) holds <vault>.kit (mode 0600), the vault's recovery kit as `make --recovery-kit`
# wrote it, and beside it <vault>.at, where that vault stands (no secret): vault=<id> and host_a=<ssh name of its machine A>.
# Its machine B is the one A's record `made` names (host_b), as tools/m2/trial.sh keeps it.
#   [M2_KITS=<folder>] [M2_STANDING="lane ja-ocr-trial"] bash tools/m2/standing_kits.sh
# For each standing vault that has a kit here: the kit is a file of mode 0600 in a folder of mode 0700, not empty, its first
# line the kit's head; this machine holds no folder of that vault; the vault that stands on A is the one its record names, and
# no kit file is left in its folder on A or on B; the units oneiron-<vault> on A and on B and oneiron-<vault>-path on A are
# active; no byte of the kit's seed (whole, or its first or last 16 hex characters) is in the journal of any of those units.
# It spends no kit: the kit is read on this machine alone and sent nowhere (the journals come here). A standing vault with no
# kit here is named in the line; at least one standing vault must have one.
# One line: "standing_kits: green (...)" or "standing_kits: red (<the first answer not expected>)". Exit 0 green, 1 red, 2 usage.
set -uo pipefail
[ $# -eq 0 ] || { sed -n '2,${/^#/!q;p}' "$0"; exit 2; }
exec < /dev/null
KITS=${M2_KITS:-$HOME/.config/oneiron/recovery-kits}
STANDING=${M2_STANDING:-lane ja-ocr-trial}
HEAD="oneiron recovery kit 1"
SSH=(ssh -o BatchMode=yes -o ConnectTimeout=10)
T=$(mktemp -d /tmp/standing-kits.XXXXXX)
trap 'rm -rf "$T"' EXIT
WHY=""; SAID=""; HAD=0
first() { cat "$@" 2>/dev/null | head -c 300 | tr '\n\t' '  '; }
# on <host> <shell text>: run there with the user's systemd reachable
on() { "${SSH[@]}" "$1" "export XDG_RUNTIME_DIR=/run/user/\$(id -u); $2"; }

# one <vault>: the checks of one standing vault whose kit is here
one() {
  local v=$1 kit=$KITS/$1.kit at=$KITS/$1.at
  local rel=.local/share/oneiron/$v unit=oneiron-$v
  # the kit, as a file
  [ "$(stat -c %a "$KITS")" = 700 ] || { WHY="the kits' folder $KITS is of mode $(stat -c %a "$KITS"), not 0700"; return 1; }
  [ -f "$kit" ] && [ ! -L "$kit" ] || { WHY="$v: $kit is no plain file"; return 1; }
  [ "$(stat -c %a "$kit")" = 600 ] || { WHY="$v: the kit is of mode $(stat -c %a "$kit"), not 0600"; return 1; }
  [ -s "$kit" ] || { WHY="$v: the kit is empty"; return 1; }
  [ "$(head -1 "$kit")" = "$HEAD" ] || { WHY="$v: the kit's first line is not \"$HEAD\""; return 1; }
  local seed; seed=$(sed -n 2p "$kit")
  [[ "$seed" =~ ^[0-9a-fA-F]{64}$ ]] || { WHY="$v: the kit's second line is no seed of 64 hex characters"; return 1; }
  # off its hosts: this machine holds no folder of the vault
  [ ! -e "$HOME/$rel" ] || { WHY="$v: this machine, which keeps the kit, holds the vault's folder ~/$rel too"; return 1; }
  # where it stands
  local id host_a host_b made_id
  id=$(sed -n 's/^vault=//p' "$at" 2>/dev/null | head -1); host_a=$(sed -n 's/^host_a=//p' "$at" 2>/dev/null | head -1)
  [ -n "$id" ] && [ -n "$host_a" ] || { WHY="$v: no record $at naming vault= and host_a= beside the kit"; return 1; }
  on "$host_a" "cat \$HOME/$rel/made" > "$T/made" 2> "$T/made.err" || { WHY="$v: A's record ~/$rel/made does not read: $(first "$T/made.err")"; return 1; }
  made_id=$(sed -n 's/^vault=//p' "$T/made" | head -1); host_b=$(sed -n 's/^host_b=//p' "$T/made" | head -1)
  [ "$made_id" = "$id" ] || { WHY="$v: the vault that stands on A is ${made_id:0:12}, the kit's record names ${id:0:12}"; return 1; }
  [ -n "$host_b" ] || { WHY="$v: A's record names no machine B"; return 1; }
  local side host u st
  for side in a b; do
    [ "$side" = a ] && host=$host_a || host=$host_b
    st=$(on "$host" "if [ -e \$HOME/$rel/kit/recovery-kit ]; then echo there; else echo none; fi" 2> "$T/k.err")
    [ "$st" = none ] || { WHY="$v: a kit file stands in the vault's folder on ${side^^} (${st:-$(first "$T/k.err")}): it is kept off its hosts"; return 1; }
  done
  # the units
  for u in "a $unit" "a $unit-path" "b $unit"; do
    read -r side u <<< "$u"
    [ "$side" = a ] && host=$host_a || host=$host_b
    st=$(on "$host" "systemctl --user is-active $u" 2>&1)
    [ "$st" = active ] || { WHY="$v: the unit $u on ${side^^} is ${st:-not known}, not active"; return 1; }
  done
  # the journals, brought here; the kit's seed is matched here and goes nowhere
  on "$host_a" "journalctl --user -u $unit -u $unit-path --no-pager -o cat" > "$T/journal.a" 2> "$T/journal.a.err" \
    || { WHY="$v: the journal of $unit on A does not read: $(first "$T/journal.a.err")"; return 1; }
  on "$host_b" "journalctl --user -u $unit --no-pager -o cat" > "$T/journal.b" 2> "$T/journal.b.err" \
    || { WHY="$v: the journal of $unit on B does not read: $(first "$T/journal.b.err")"; return 1; }
  local f
  for f in journal.a journal.b; do
    if grep -qiF -f <(printf '%s\n%s\n%s\n' "$seed" "${seed:0:16}" "${seed:48:16}") "$T/$f"; then
      WHY="$v: a part of the kit's seed is in the $f of its units (not printed here)"; return 1
    fi
  done
  SAID="${SAID:+$SAID; }$v: its kit stands here, $(stat -c %s "$kit") bytes at 0600 in 0700, and nowhere in the vault's folder on A or B; vault ${id:0:12} stands on A and B, $unit active on both and $unit-path on A; the journals of those units ($(wc -l < "$T/journal.a") lines on A, $(wc -l < "$T/journal.b") on B) hold no byte of its seed"
}

check() {
  [ -d "$KITS" ] || { WHY="no kits' folder $KITS on this machine"; return 1; }
  local v
  for v in $STANDING; do
    if [ -e "$KITS/$v.kit" ]; then one "$v" || return 1; HAD=$((HAD + 1))
    else SAID="${SAID:+$SAID; }$v: no kit here"; fi
  done
  [ "$HAD" -gt 0 ] || { WHY="no standing vault ($STANDING) has a kit in $KITS"; return 1; }
  WHY="$HAD of $(wc -w <<< "$STANDING") standing vaults have a kit kept off their hosts: $SAID"
}

if check; then echo "standing_kits: green ($WHY)"; exit 0; else echo "standing_kits: red ($WHY)"; exit 1; fi
