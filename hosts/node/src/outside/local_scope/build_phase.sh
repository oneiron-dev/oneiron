# The build phase of a training unit, run by `/bin/sh -c` before the program (its words: `training::unit_command`).

# The time now in milliseconds; in whole seconds where `date` tells no nanoseconds.
ms() {
  t=$(date +%s%N 2>/dev/null)
  case $t in
    *[!0-9]* | '')
      t=$(( $(date +%s) * 1000000000 ))
      ;;
  esac
  echo $(( t / 1000000 ))
}

began=$(ms)
steps=$1
shift
while [ "$steps" -gt 0 ]; do
  n=$1
  log=$2
  ended=$3
  o=$4
  shift 4
  case $log in
    */*)
      mkdir -p -- "${log%/*}" || exit 125
      ;;
  esac
  (
    # The folders of the step's outputs; then its pairs and its words, moved behind the rest, which is dropped.
    i=0
    while [ "$i" -lt "$o" ]; do
      case $1 in
        */*)
          mkdir -p -- "${1%/*}" || exit 125
          ;;
      esac
      shift
      i=$((i + 1))
    done
    e=$1
    shift
    i=0
    while [ "$i" -lt "$e" ]; do
      set -- "$@" "$1"
      shift
      i=$((i + 1))
    done
    k=$1
    shift
    i=0
    while [ "$i" -lt "$k" ]; do
      set -- "$@" "$1"
      shift
      i=$((i + 1))
    done
    shift $(($# - e - k))
    exec env -i "$@"
  ) >"$log" 2>&1 </dev/null
  code=$?
  echo "$code" >"$ended"
  echo "build step $n ended with $code"
  if [ "$code" -ne 0 ]; then
    echo "build step $n failed, so the program does not start: its log is the output $log"
    exit "$code"
  fi
  i=0
  while [ "$i" -lt "$o" ]; do
    chmod a-w -- "$1" 2>/dev/null
    shift
    i=$((i + 1))
  done
  e=$1
  shift $((e + 1))
  k=$1
  shift $((k + 1))
  steps=$((steps - 1))
done
echo "build phase $(( $(ms) - began )) ms"
exec "$@"
