#!/usr/bin/env bash
# Eight actual receipt-bound landings and eight post-landing exports on the 150-task, 2,000-turn fixture.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd); eval "$(sed '/^need_a /,$d' "$here/team_mixed_day.sh")"
mkdir "$T/bin";cat > "$T/bin/git" <<EOF
#!/bin/sh
if [ "\$1" = push ]; then echo ack >> '$T/acks'; exit 0; fi
exec /usr/bin/git "\$@"
EOF
chmod 700 "$T/bin/git"; export PATH="$T/bin:$PATH" GIT_ALLOW_PROTOCOL=file
eval "$(sed -n '/^need_a /,/^done$/p' "$here/team_mixed_day.sh")"
TEAM_MEASURE_PAGE=1 TEAM_PAGE_BUDGET=8000 TEAM_STEPS=250 python3 -IBu "$here/team2_day.py" "$T" "$M1_PROGRAM" "$PLACE" || exit $?
python3 -IBu "$here/team2_land_at_size.py" "$T" "$M1_PROGRAM" "$PLACE"
