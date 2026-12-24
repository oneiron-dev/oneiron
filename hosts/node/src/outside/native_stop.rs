//! Scoped native cancellation for [`ProcessPort`].
//!
//! One admitted effect is bound to `(act, admitted_wire)`, its earliest absolute deadline
//! (`deadline`, `WireRequest.within_ms`, active `run_deadline`, and tightened `read()` cutoffs),
//! and a bounded fresh-read callback. Unrelated non-native `ProcessPort` callers stay on the
//! untouched port path. While a fenced `sandbox-run` (or confined `bwrap`) child runs, this module
//! pins each guest PID namespace by open descriptor (so namespace inode reuse can never touch a
//! neighbouring run), pauses the guest PID namespace init with `SIGSTOP` during the `SIGTERM`
//! grace window (up to 2 s on revocation/controller loss, or shortened pre-expiry grace so
//! `SIGTERM` fires before a deadline / shortened lease and `SIGKILL` fires at expiry), delivers
//! `SIGTERM` cleanly without killing trap-handler cleanup children, resumes init as soon as the
//! guest tree exits or escalates to `SIGKILL` on init at the grace limit so the whole tree is empty
//! promptly, drains everything before releasing the slot, and attaches a matching parent-loss
//! watcher.

use super::confine::{BWRAP, Confine};
use super::process::{self, Asked, ProcessPort};
use core_base::fingerprint::Id;
use core_gate::effect::{SendOutcome, WireRequest};
use core_pack_api::FarAnswer;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
#[cfg(target_os = "linux")]
use std::ffi::c_long;
use std::fs::{self, File};
use std::os::fd::OwnedFd;
#[cfg(target_os = "linux")]
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::process::CommandExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(20);
const FRESH_READ_LIMIT: Duration = Duration::from_millis(350);
const PHASE_WAIT: Duration = Duration::from_millis(40);
const CLEANUP_GRACE: Duration = Duration::from_millis(500);
const GRACE: Duration = Duration::from_secs(2);
const DEADLINE_GRACE: Duration = Duration::from_millis(500);
const REAP_GRACE: Duration = Duration::from_millis(400);
const ZOMBIE_DRAIN_CAP: Duration = Duration::from_millis(500);
const KILL_POLL: Duration = Duration::from_millis(15);
const GIT_CANCEL_GRACE: Duration = Duration::from_millis(1200);

const SIGTERM: i32 = 15;
const SIGKILL: i32 = 9;
#[cfg(target_os = "linux")]
const SIGCONT: i32 = 18;
#[cfg(target_os = "linux")]
const SIGSTOP: i32 = 19;
#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
const SIGCONT: i32 = 19;
#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
const SIGSTOP: i32 = 17;
#[cfg(not(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
)))]
const SIGCONT: i32 = libc::SIGCONT;
#[cfg(not(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
)))]
const SIGSTOP: i32 = libc::SIGSTOP;
const SIGTERM_MASK: u64 = 1u64 << (SIGTERM - 1);
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const POLLIN: i16 = 1;
const EPERM: i32 = 1;
const ESRCH: i32 = 3;
const EINTR: i32 = 4;
const WNOHANG: i32 = 1;
#[cfg(target_os = "linux")]
const P_PIDFD: u32 = 3;
#[cfg(target_os = "linux")]
const WEXITED: i32 = 4;
#[cfg(target_os = "linux")]
const CLOSE_RANGE_CLOEXEC: c_long = 4;
#[cfg(target_os = "linux")]
const SYS_PIDFD_SEND_SIGNAL: c_long = 424;
#[cfg(target_os = "linux")]
const SYS_PIDFD_OPEN: c_long = 434;
#[cfg(target_os = "linux")]
const SYS_CLOSE_RANGE: c_long = 436;

static RUN_SEQ: AtomicU64 = AtomicU64::new(0);

// Parent-loss watcher with a 2 s grace boundary (never the generic 5 s watch): on stdin EOF
// (controller death), BFS from `$1` to find the guest PID namespace init, pin its namespace on
// fd 3 (`command exec` so POSIX sh never aborts if it just exited), pause guest init with
// `SIGSTOP` while delivering ordered `SIGTERM` across the guest tree (untrapped wrappers first,
// then trappers, then pre-existing foreground children of trappers without killing cleanup
// subprocesses spawned by a trap), resume init with `SIGCONT` as soon as the guest tree exits, or
// escalate to `SIGKILL` on guest init at 2 s so `wait_on` and `sandbox-run` reap cleanly before
// falling back to `$1`, its descendants and its group.
const NATIVE_WATCH: &str = r#"t_spawn=$(date +%s%3N 2>/dev/null || echo 0)
now=0
proc_start() {
  ps_pid="$1"
  ps_st=""
  ps_pgrp=""
  read -r ps_line < "/proc/$ps_pid/stat" 2>/dev/null || return 1
  ps_rest="${ps_line##*) }"
  set -- $ps_rest
  [ "$#" -ge 20 ] || return 1
  ps_pgrp="$3"
  shift 19
  ps_st="$1"
  [ -n "$ps_st" ]
}
root_st=""
if proc_start "$1"
then
  root_st="$ps_st"
fi
read line
t0=$(date +%s%3N 2>/dev/null || echo 0)
me=$(stat -L -c %d:%i /proc/self/ns/pid 2>/dev/null)
ns=""
init=""
init_stopped=0
init_set=""
termed=" "
termed_at=" "
seen_at=" "
host_termed=0
host_tracked=" "
host_termed_ents=" "
i=0
elapsed_ms() {
  if [ "$t0" -gt 0 ]
  then
    now=$(date +%s%3N 2>/dev/null || echo 0)
    if [ "$now" -gt "$t0" ]
    then
      el=$((now - t0))
      return 0
    fi
  fi
  el=$((i * 50))
}
is_live() {
  il_st=""
  while read -r il_k il_v _
  do
    case "$il_k" in
      State:) il_st="$il_v" ;;
    esac
  done < "/proc/$1/status" 2>/dev/null
  [ -n "$il_st" ] && [ "$il_st" != "Z" ] && [ "$il_st" != "X" ]
}
proc_info() {
  pi_st=""
  pi_ppid=""
  pi_np=""
  pi_pgid=""
  pi_sid=""
  pi_trap=0
  while read -r pi_k pi_rest
  do
    case "$pi_k" in
      State:)
        set -- $pi_rest
        pi_st="$1" ;;
      PPid:)
        set -- $pi_rest
        pi_ppid="$1" ;;
      NSpid:)
        for pi_tok in $pi_rest
        do
          pi_np="$pi_tok"
        done ;;
      NSpgid:)
        for pi_tok in $pi_rest
        do
          pi_pgid="$pi_tok"
        done ;;
      NSsid:)
        for pi_tok in $pi_rest
        do
          pi_sid="$pi_tok"
        done ;;
      SigCgt:|SigIgn:|SigBlk:)
        set -- $pi_rest
        pi_low="${1#${1%????}}"
        if [ -n "$pi_low" ] && [ $(( (0x$pi_low >> 14) & 1 )) -eq 1 ]
        then
          pi_trap=1
        fi ;;
    esac
  done < "/proc/$1/status" 2>/dev/null
}
find_init() {
  if [ -n "$init" ] && [ -n "$ns" ]
  then
    [ "$(stat -L -c %d:%i "/proc/$init/ns/pid" 2>/dev/null)" = "$ns" ] && return 0
    init=""
    ns=""
    init_stopped=0
    init_set=""
  fi
  q="$1"
  while [ -n "$q" ] && [ -z "$init" ]
  do
    next=""
    for p in $q
    do
      t=$(stat -L -c %d:%i "/proc/$p/ns/pid" 2>/dev/null)
      if [ -n "$t" ] && [ "$t" != "$me" ]
      then
        init="$p"
        break
      fi
      for c in "/proc/$p"/task/*/children
      do
        [ -r "$c" ] || continue
        kids=""
        read -r kids < "$c" 2>/dev/null || true
        [ -n "$kids" ] && next="$next $kids"
      done
    done
    q="$next"
  done
  if [ -n "$init" ] && [ -z "$ns" ]
  then
    if command exec 3< "/proc/$init/ns/pid" 2>/dev/null
    then
      ns=$(stat -L -c %d:%i /proc/self/fd/3 2>/dev/null)
    fi
    if [ -z "$ns" ]
    then
      init=""
    fi
  fi
}
ns_alive() {
  [ -n "$init" ] && [ -n "$ns" ] || return 1
  [ "$(stat -L -c %d:%i "/proc/$init/ns/pid" 2>/dev/null)" = "$ns" ] || return 1
  is_live "$init"
}
termed_ms() {
  tm=""
  case "$termed_at" in
    *" $1:"*)
      rest="${termed_at#*" $1:"}"
      tm="${rest%% *}" ;;
  esac
}
seen_ms() {
  sm=""
  case "$seen_at" in
    *" $1:"*)
      rest="${seen_at#*" $1:"}"
      sm="${rest%% *}" ;;
  esac
}
ppid_lookup() {
  pl_ppid=""
  case "$ppid_map" in
    *" $1:"*)
      rest="${ppid_map#*" $1:"}"
      pl_ppid="${rest%% *}" ;;
  esac
}
trapper_ancestor() {
  ta=""
  cur="$1"
  step=0
  while [ "$step" -lt 16 ]
  do
    ppid_lookup "$cur"
    [ -n "$pl_ppid" ] || return 0
    case "$trappers" in
      *" $pl_ppid "*)
        ta="$pl_ppid"
        return 0 ;;
    esac
    [ "$pl_ppid" = "$cur" ] && return 0
    cur="$pl_ppid"
    step=$((step + 1))
  done
}
collect_workers() {
  any_live=0
  q=""
  for c in "/proc/$init"/task/*/children
  do
    [ -r "$c" ] || continue
    kids=""
    read -r kids < "$c" 2>/dev/null || true
    [ -n "$kids" ] && q="$q $kids"
  done
  all=""
  while [ -n "$q" ]
  do
    next=""
    for p in $q
    do
      [ "$(stat -L -c %d:%i "/proc/$p/ns/pid" 2>/dev/null)" = "$ns" ] || continue
      all="$p $all"
      for c in "/proc/$p"/task/*/children
      do
        [ -r "$c" ] || continue
        kids=""
        read -r kids < "$c" 2>/dev/null || true
        [ -n "$kids" ] && next="$next $kids"
      done
    done
    q="$next"
  done
  trapper_list=""
  other_list=""
  ppid_map=" "
  trappers=" "
  root_pgid=""
  root_sid=""
  for p in $all
  do
    proc_info "$p"
    [ -n "$pi_st" ] && [ "$pi_st" != "Z" ] && [ "$pi_st" != "X" ] || continue
    [ "$pi_np" = "1" ] && continue
    any_live=1
    ppid_map="$ppid_map$p:$pi_ppid "
    if [ "$pi_trap" = 1 ]
    then
      trappers="$trappers$p "
      trapper_list="$trapper_list $p"
    else
      other_list="$p $other_list"
    fi
    if [ "$pi_np" = "2" ]
    then
      root_pgid="$pi_pgid"
      root_sid="$pi_sid"
    fi
  done
}
send_ns_term() {
  [ "$(stat -L -c %d:%i "/proc/$1/ns/pid" 2>/dev/null)" = "$ns" ] || return 1
  if kill -TERM "$1" 2>/dev/null
  then
    elapsed_ms
    termed="$termed$1 "
    termed_at="$termed_at$1:$el "
    return 0
  fi
  return 1
}
start_guest_term() {
  if [ "$init_stopped" = 0 ] && [ "$(stat -L -c %d:%i "/proc/$init/ns/pid" 2>/dev/null)" = "$ns" ]
  then
    kill -STOP "$init" 2>/dev/null && init_stopped=1
  fi
  init_set=" $trapper_list $other_list "
  phase1=""
  for p in $other_list
  do
    trapper_ancestor "$p"
    [ -n "$ta" ] && continue
    if send_ns_term "$p"
    then
      phase1="$phase1 $p"
    fi
  done
  if [ -n "$phase1" ]
  then
    w=0
    while [ "$w" -lt 4 ]
    do
      still=0
      for p in $phase1
      do
        if [ "$(stat -L -c %d:%i "/proc/$p/ns/pid" 2>/dev/null)" = "$ns" ] && is_live "$p"
        then
          still=1
          break
        fi
      done
      [ "$still" = 0 ] && break
      sleep 0.01
      w=$((w + 1))
    done
  fi
  for p in $trapper_list
  do
    send_ns_term "$p" || true
  done
}
step_guest_term() {
  collect_workers
  if [ "$any_live" = 0 ]
  then
    if [ "$init_stopped" = 1 ] && [ "$(stat -L -c %d:%i "/proc/$init/ns/pid" 2>/dev/null)" = "$ns" ]
    then
      kill -CONT "$init" 2>/dev/null || true
      init_stopped=0
    fi
    return 0
  fi
  if [ -z "$init_set" ]
  then
    start_guest_term
    return 0
  fi
  elapsed_ms
  for p in $trapper_list $other_list
  do
    case "$termed" in
      *" $p "*) continue ;;
    esac
    in_init=0
    case "$init_set" in
      *" $p "*) in_init=1 ;;
    esac
    trapper_ancestor "$p"
    if [ "$in_init" = 1 ]
    then
      if [ -n "$ta" ]
      then
        termed_ms "$ta"
        if [ -z "$tm" ] || [ $((el - tm)) -lt 40 ]
        then
          [ "$el" -lt 100 ] && continue
        fi
      fi
      send_ns_term "$p" || true
    else
      if [ -n "$ta" ]
      then
        case "$termed" in
          *" $ta "*)
            proc_info "$p"
            is_e=0
            if [ "$pi_ppid" = "$init" ]
            then
              is_e=1
            elif [ -n "$root_sid" ] && [ -n "$pi_sid" ] && [ "$pi_sid" != "$root_sid" ]
            then
              is_e=1
            elif [ -n "$root_pgid" ] && [ -n "$pi_pgid" ] && [ "$pi_pgid" != "$root_pgid" ]
            then
              is_e=1
            fi
            if [ "$is_e" = 0 ]
            then
              seen_ms "$p"
              if [ -z "$sm" ]
              then
                seen_at="$seen_at$p:$el "
                continue
              elif [ $((el - sm)) -lt 500 ]
              then
                continue
              fi
            fi ;;
        esac
      fi
      send_ns_term "$p" || true
    fi
  done
}
root_live() {
  rl_pid="$1"
  is_live "$rl_pid" || return 1
  if [ -n "$root_st" ]
  then
    proc_start "$rl_pid" || return 1
    [ "$ps_st" = "$root_st" ] || return 1
  fi
  return 0
}
pgid_live() {
  pl_pg="$1"
  if kill -s 0 -- "-$pl_pg" 2>/dev/null
  then
    return 0
  fi
  pl_err=$(kill -s 0 -- "-$pl_pg" 2>&1)
  case "$pl_err" in
    *"Operation not permitted"*|*"not permitted"*) return 0 ;;
  esac
  return 1
}
pgid_has_non_zombie() {
  pnz_target="$1"
  for pnz_f in /proc/[0-9]*/stat
  do
    [ -r "$pnz_f" ] || continue
    read -r pnz_line < "$pnz_f" 2>/dev/null || continue
    pnz_rest="${pnz_line##*) }"
    set -- $pnz_rest
    [ "${3:-}" = "$pnz_target" ] || continue
    [ "${1:-}" != "Z" ] && [ "${1:-}" != "X" ] && return 0
  done
  return 1
}
scan_host_tree() {
  sh_root="$1"
  sh_q=""
  sh_kept=" "
  if root_live "$sh_root"
  then
    sh_q="$sh_root"
  fi
  for sh_ent in $host_tracked
  do
    sh_p="${sh_ent%%:*}"
    sh_s="${sh_ent#*:}"
    if is_live "$sh_p" && proc_start "$sh_p" && [ "$ps_st" = "$sh_s" ] && [ "$(stat -L -c %d:%i "/proc/$sh_p/ns/pid" 2>/dev/null)" = "$me" ]
    then
      case "$sh_kept" in
        *" $sh_ent "*) ;;
        *) sh_kept="$sh_kept$sh_ent " ;;
      esac
      sh_q="$sh_q $sh_p"
    fi
  done
  if pgid_live "$sh_root"
  then
    for sh_f in /proc/[0-9]*/stat
    do
      [ -r "$sh_f" ] || continue
      read -r sh_line < "$sh_f" 2>/dev/null || continue
      sh_rest="${sh_line##*) }"
      set -- $sh_rest
      [ "${3:-}" = "$sh_root" ] || continue
      [ "${1:-}" != "Z" ] && [ "${1:-}" != "X" ] || continue
      sh_p="${sh_f#/proc/}"
      sh_p="${sh_p%/stat}"
      [ "$#" -ge 20 ] || continue
      shift 19
      sh_s="$1"
      [ "$(stat -L -c %d:%i "/proc/$sh_p/ns/pid" 2>/dev/null)" = "$me" ] || continue
      if [ "$sh_p" != "$sh_root" ]
      then
        sh_ent="$sh_p:$sh_s"
        case "$sh_kept" in
          *" $sh_ent "*) ;;
          *) sh_kept="$sh_kept$sh_ent " ;;
        esac
      fi
      sh_q="$sh_q $sh_p"
    done
  fi
  sh_seen=" "
  while [ -n "$sh_q" ]
  do
    sh_next=""
    for sh_p in $sh_q
    do
      case "$sh_seen" in
        *" $sh_p "*) continue ;;
      esac
      sh_seen="$sh_seen$sh_p "
      for sh_c in "/proc/$sh_p"/task/*/children
      do
        [ -r "$sh_c" ] || continue
        sh_kids=""
        read -r sh_kids < "$sh_c" 2>/dev/null || true
        for sh_k in $sh_kids
        do
          case "$sh_seen" in
            *" $sh_k "*) continue ;;
          esac
          [ "$(stat -L -c %d:%i "/proc/$sh_k/ns/pid" 2>/dev/null)" = "$me" ] || continue
          if is_live "$sh_k" && proc_start "$sh_k"
          then
            sh_ent="$sh_k:$ps_st"
            case "$sh_kept" in
              *" $sh_ent "*) ;;
              *) sh_kept="$sh_kept$sh_ent " ;;
            esac
            sh_next="$sh_next $sh_k"
          fi
        done
      done
    done
    sh_q="$sh_next"
  done
  host_tracked="$sh_kept"
}
host_tracked_live() {
  for ht_ent in $host_tracked
  do
    ht_p="${ht_ent%%:*}"
    ht_s="${ht_ent#*:}"
    if is_live "$ht_p" && proc_start "$ht_p" && [ "$ps_st" = "$ht_s" ] && [ "$(stat -L -c %d:%i "/proc/$ht_p/ns/pid" 2>/dev/null)" = "$me" ]
    then
      return 0
    fi
  done
  return 1
}
term_new_host_tree() {
  tn_root="$1"
  scan_host_tree "$tn_root"
  for tn_ent in $host_tracked
  do
    case "$host_termed_ents" in
      *" $tn_ent "*) continue ;;
    esac
    tn_p="${tn_ent%%:*}"
    tn_s="${tn_ent#*:}"
    if proc_start "$tn_p" && [ "$ps_st" = "$tn_s" ] && [ "$(stat -L -c %d:%i "/proc/$tn_p/ns/pid" 2>/dev/null)" = "$me" ]
    then
      host_termed_ents="$host_termed_ents$tn_ent "
      kill -TERM "$tn_p" 2>/dev/null || true
    fi
  done
}
kill_host_tree() {
  sig="$1"
  kh_root="$2"
  scan_host_tree "$kh_root"
  if [ "$sig" = "TERM" ]
  then
    kill -s TERM -- "-$kh_root" 2>/dev/null || true
    if root_live "$kh_root" && proc_start "$kh_root" && [ "$ps_pgrp" != "$kh_root" ]
    then
      kill -TERM "$kh_root" 2>/dev/null || true
    fi
    for kh_ent in $host_tracked
    do
      case "$host_termed_ents" in
        *" $kh_ent "*) continue ;;
      esac
      kh_p="${kh_ent%%:*}"
      kh_s="${kh_ent#*:}"
      if proc_start "$kh_p" && [ "$ps_st" = "$kh_s" ] && [ "$(stat -L -c %d:%i "/proc/$kh_p/ns/pid" 2>/dev/null)" = "$me" ]
      then
        host_termed_ents="$host_termed_ents$kh_ent "
        [ "$ps_pgrp" != "$kh_root" ] && kill -TERM "$kh_p" 2>/dev/null || true
      fi
    done
  else
    for kh_ent in $host_tracked
    do
      kh_p="${kh_ent%%:*}"
      kh_s="${kh_ent#*:}"
      if proc_start "$kh_p" && [ "$ps_st" = "$kh_s" ] && [ "$(stat -L -c %d:%i "/proc/$kh_p/ns/pid" 2>/dev/null)" = "$me" ]
      then
        kill "-$sig" "$kh_p" 2>/dev/null || true
      fi
    done
    if root_live "$kh_root"
    then
      kill "-$sig" "$kh_root" 2>/dev/null || true
    fi
    kill -s "$sig" -- "-$kh_root" 2>/dev/null || true
  fi
}
find_init "$1"
if [ -n "$init" ] && [ -n "$ns" ]
then
  step_guest_term
fi
if [ -z "$init_set" ]
then
  kill_host_tree TERM "$1"
  host_termed=1
fi
while root_live "$1" || ns_alive || pgid_live "$1" || host_tracked_live
do
  elapsed_ms
  [ "$el" -ge 2000 ] && break
  if [ -n "$2" ] && [ "$2" -gt 0 ] && [ "$t_spawn" -gt 0 ] && [ "$now" -gt "$t_spawn" ] && [ $((now - t_spawn)) -ge "$2" ]
  then
    break
  fi
  sleep 0.05
  i=$((i + 1))
  find_init "$1"
  if [ -n "$init" ] && [ -n "$ns" ]
  then
    step_guest_term
  elif [ "$host_termed" = 0 ]
  then
    kill_host_tree TERM "$1"
    host_termed=1
  else
    term_new_host_tree "$1"
  fi
done
find_init "$1"
if [ -n "$init" ] && [ -n "$ns" ]
then
  cur=$(stat -L -c %d:%i "/proc/$init/ns/pid" 2>/dev/null)
  [ "$cur" = "$ns" ] && kill -KILL "$init" 2>/dev/null
  j=0
  while [ "$j" -lt 8 ]
  do
    if ! root_live "$1" && ! ns_alive
    then
      break
    fi
    cur=$(stat -L -c %d:%i "/proc/$init/ns/pid" 2>/dev/null)
    [ "$cur" = "$ns" ] && kill -KILL "$init" 2>/dev/null
    sleep 0.05
    j=$((j + 1))
  done
fi
k=0
z_ticks=0
while root_live "$1" || pgid_live "$1" || host_tracked_live
do
  kill_host_tree KILL "$1"
  if ! root_live "$1" && ! host_tracked_live && ! pgid_has_non_zombie "$1"
  then
    z_ticks=$((z_ticks + 1))
    [ "$z_ticks" -ge 10 ] && break
  else
    z_ticks=0
  fi
  k=$((k + 1))
  [ "$k" -ge 200 ] && break
  sleep 0.05
done"#;

type ReadFn = Arc<dyn Fn() -> Option<Instant> + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct NsId {
    dev: u64,
    ino: u64,
}

struct ProcStatus {
    ns_pid: u32,
    ns_pgid: Option<u32>,
    ns_sid: Option<u32>,
    ppid: u32,
    zombie: bool,
    handles_term: bool,
}

#[derive(Clone, Copy, Debug)]
struct GuestProc {
    pid: u32,
    inner_pid: u32,
    ns_pgid: Option<u32>,
    ns_sid: Option<u32>,
    ppid: u32,
    ns: NsId,
    zombie: bool,
    handles_term: bool,
}

struct PermitState {
    until: Instant,
    revoked: bool,
    active: bool,
}

impl PermitState {
    fn tighten(&mut self, cutoff: Instant) {
        self.until = self.until.min(cutoff);
    }

    fn current_deadline(&mut self) -> Instant {
        if let Some(end) = core_pack_api::runner::run_deadline() {
            self.tighten(end);
        }
        self.until
    }

    fn current_until(&mut self) -> Option<Instant> {
        if self.revoked {
            return None;
        }
        Some(self.current_deadline())
    }
}

pub(super) struct Permit {
    act: Id,
    admitted_wire: Vec<u8>,
    read: ReadFn,
    state: Mutex<PermitState>,
}

impl std::fmt::Debug for Permit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Permit")
            .field("act", &self.act)
            .finish_non_exhaustive()
    }
}

impl ProcessPort {
    /// Scope this port (and its clones) to one admitted native run. The binding, earliest absolute
    /// deadline and fresh-read callback come strictly from the controller; command text and worker
    /// environment never select or disable this mode.
    pub fn with_native_stop(
        mut self,
        act: Id,
        admitted_wire: &[u8],
        deadline: Instant,
        read: impl Fn() -> Option<Instant> + Send + Sync + 'static,
    ) -> Self {
        let until = initial_deadline(admitted_wire, deadline, Instant::now());
        self.native = Some(Arc::new(Permit {
            act,
            admitted_wire: admitted_wire.to_vec(),
            read: Arc::new(read),
            state: Mutex::new(PermitState {
                until,
                revoked: false,
                active: false,
            }),
        }));
        self
    }
}

fn initial_deadline(admitted_wire: &[u8], deadline: Instant, bound_at: Instant) -> Instant {
    let mut until = deadline;
    if let Some(ms) = WireRequest::read(admitted_wire).and_then(|wire| wire.within_ms)
        && let Some(end) = bound_at.checked_add(Duration::from_millis(ms))
    {
        until = until.min(end);
    }
    if let Some(end) = core_pack_api::runner::run_deadline() {
        until = until.min(end);
    }
    until
}

fn deadline_grace_lead(remaining: Duration) -> Duration {
    DEADLINE_GRACE.min(remaining / 2)
}

fn deadline_term_at(now: Instant, until: Instant) -> Instant {
    let remaining = until.saturating_duration_since(now);
    let lead = deadline_grace_lead(remaining);
    until.checked_sub(lead).unwrap_or(now)
}

#[derive(Clone, Copy, Debug)]
struct DeadlineSchedule {
    until: Instant,
    term_at: Instant,
}

impl DeadlineSchedule {
    fn new(now: Instant, until: Instant) -> Self {
        Self {
            until,
            term_at: deadline_term_at(now, until),
        }
    }

    fn tighten(&mut self, now: Instant, new_until: Instant) {
        if new_until < self.until {
            self.until = new_until;
            let candidate = deadline_term_at(now, new_until);
            self.term_at = self.term_at.min(candidate).min(new_until);
        }
    }
}

fn denied(why: &str) -> SendOutcome {
    SendOutcome::Failed { why: why.into() }
}

struct SlotGuard<'a>(&'a Permit);

impl Drop for SlotGuard<'_> {
    fn drop(&mut self) {
        self.0.lock_state().active = false;
    }
}

struct Prepared<'a> {
    watch: Watch<'a>,
    until: Instant,
    fenced: bool,
    keep: usize,
    tree: Option<serde_json::Value>,
    files: RunFiles,
    command: Command,
    host_death_wr: Option<OwnedFd>,
    // Keep `_slot` last so child draining and temp cleanup finish before releasing the slot.
    _slot: SlotGuard<'a>,
}

impl Permit {
    fn lock_state(&self) -> MutexGuard<'_, PermitState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn revoke(&self) {
        self.lock_state().revoked = true;
    }

    fn current_deadline(&self) -> Instant {
        self.lock_state().current_deadline()
    }

    fn acquire_slot(&self) -> Option<SlotGuard<'_>> {
        let mut state = self.lock_state();
        if state.revoked || state.active {
            return None;
        }
        state.active = true;
        Some(SlotGuard(self))
    }

    fn verify_request(
        &self,
        port: &ProcessPort,
        act: Id,
        request: &[u8],
    ) -> Result<(PathBuf, Option<PathBuf>, Asked), SendOutcome> {
        if act != self.act || request != self.admitted_wire.as_slice() {
            return Err(denied("native request does not match admitted effect"));
        }
        let wire = WireRequest::read(request)
            .filter(|w| !w.destination.is_empty())
            .ok_or_else(|| denied("native request is not a valid admitted wire request"))?;
        let asked: Asked = serde_json::from_slice(&wire.payload)
            .map_err(|e| denied(&format!("the request's body is no run: {e}")))?;
        let worktree = checked_worktree(&asked.worktree, &port.confine)
            .ok_or_else(|| denied("no valid separate native worktree"))?;
        let runner = runner_exe();
        let runner = port.program.clone().or(runner);
        let fenced = asked.fenced && !asked.owners;
        if fenced && runner.is_none() {
            return Err(denied("sandbox runner program was not found"));
        }
        Ok((worktree, runner, asked))
    }

    fn prepare(
        &self,
        port: &ProcessPort,
        act: Id,
        request: &[u8],
    ) -> Result<Prepared<'_>, SendOutcome> {
        let (worktree, runner, asked) = self.verify_request(port, act, request)?;
        let slot = self
            .acquire_slot()
            .ok_or_else(|| denied("native permit is revoked or already active"))?;
        let mut watch =
            Watch::new(self).ok_or_else(|| denied("native stop reader thread was not started"))?;
        let _ = watch
            .refresh()
            .ok_or_else(|| denied("native permit lost or expired before tree check"))?;
        let tree = if asked.tree {
            tree_of_guarded(&asked.worktree, &mut watch)
                .ok_or_else(|| denied("native permit lost or expired after tree check"))?
        } else {
            None
        };
        let mut files = RunFiles::prepare(act);
        let fenced = asked.fenced && !asked.owners;
        let (command, host_death_wr) =
            build_command(port, runner.as_deref(), &worktree, &asked, &mut files)
                .ok_or_else(|| denied("native run output files were not opened"))?;
        let until = watch
            .refresh()
            .ok_or_else(|| denied("native permit lost or expired before spawn"))?;
        if Instant::now() >= until {
            self.revoke();
            return Err(denied("native permit expired before spawn"));
        }
        Ok(Prepared {
            watch,
            until,
            fenced,
            keep: asked.keep,
            tree,
            files,
            command,
            host_death_wr,
            _slot: slot,
        })
    }

    pub(super) fn send(&self, port: &ProcessPort, act: Id, request: &[u8]) -> SendOutcome {
        let Prepared {
            _slot,
            mut watch,
            until,
            fenced,
            keep,
            tree,
            files,
            mut command,
            host_death_wr,
        } = match self.prepare(port, act, request) {
            Ok(prepared) => prepared,
            Err(outcome) => return outcome,
        };
        let started = Instant::now();
        let schedule = DeadlineSchedule::new(started, until);
        let Ok(child) = command.spawn() else {
            return denied("native program was not started");
        };
        let cap_ms = until.saturating_duration_since(started).as_millis();
        let watcher_cap_ms = if cap_ms <= 3_600_000 {
            (cap_ms as u64).max(1)
        } else {
            0
        };
        let Some(mut run) = RunningChild::start(child, watcher_cap_ms, host_death_wr) else {
            return denied("native parent-loss watcher was not started");
        };
        let Some(status) = run.wait_or_cancel(&mut watch, self, schedule) else {
            drop(run);
            return SendOutcome::Unknown;
        };
        drop(run);
        let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        if watch.refresh().is_none() {
            return SendOutcome::Unknown;
        }
        let body = if fenced {
            let body = process::fenced_answer(&files.out, &files.err, status.code(), millis, tree);
            if let Some(refused) = body.get("refused").and_then(|v| v.as_str()) {
                return denied(refused);
            }
            body
        } else {
            serde_json::json!({
                "exit": status.code(),
                "millis": millis,
                "out": process::last_lines(&files.out, keep),
                "err": process::last_lines(&files.err, keep),
                "tree": tree,
            })
        };
        let answer = FarAnswer {
            status: 200,
            body: body.to_string().into_bytes(),
            headers: Vec::new(),
        };
        SendOutcome::Sent {
            answer: answer.encode(),
        }
    }
}

fn run_git_guarded(
    worktree: &str,
    args: &[&str],
    watch: &mut Watch<'_>,
) -> Option<Option<Vec<u8>>> {
    let seq = RUN_SEQ.fetch_add(1, Ordering::Relaxed);
    let out_path = std::env::temp_dir().join(format!(
        "host-node-native-git-{}-{seq}.out",
        std::process::id()
    ));
    struct GitOut(PathBuf);
    impl Drop for GitOut {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let _guard = GitOut(out_path.clone());
    let Ok(out_file) = File::create(&out_path) else {
        return Some(None);
    };
    let mut command = Command::new("git");
    command
        .args(args)
        .current_dir(worktree)
        .stdin(Stdio::null())
        .stdout(out_file)
        .stderr(Stdio::null())
        .process_group(0);
    close_extra_fds(&mut command);
    let Ok(mut child) = command.spawn() else {
        return Some(None);
    };
    let pid = child.id();
    let pidfd = open_pidfd(pid);
    let mut cancelled_at: Option<Instant> = None;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(_) => {
                signal_group(pid, SIGKILL);
                let _ = child.wait();
                return None;
            }
        }
        if let Some(since) = cancelled_at {
            if since.elapsed() >= GIT_CANCEL_GRACE {
                signal_group(pid, SIGTERM);
                let term_until = Instant::now() + Duration::from_millis(200);
                let mut done = false;
                while Instant::now() < term_until {
                    if matches!(child.try_wait(), Ok(Some(_))) {
                        done = true;
                        break;
                    }
                    wait_pidfd(&pidfd, Duration::from_millis(10));
                }
                if !done {
                    signal_group(pid, SIGKILL);
                    let _ = child.wait();
                }
                return None;
            }
            wait_pidfd(&pidfd, Duration::from_millis(10));
            continue;
        }
        if watch.refresh().is_none() {
            cancelled_at = Some(Instant::now());
            wait_pidfd(&pidfd, Duration::from_millis(10));
            continue;
        }
        wait_pidfd(&pidfd, POLL);
    };
    if cancelled_at.is_some() {
        return None;
    }
    let bytes = status
        .filter(|s| s.success())
        .and_then(|_| fs::read(&out_path).ok());
    Some(bytes)
}

fn tree_of_guarded(worktree: &str, watch: &mut Watch<'_>) -> Option<Option<serde_json::Value>> {
    let rev = run_git_guarded(worktree, &["rev-parse", "--verify", "HEAD^{commit}"], watch)?;
    watch.refresh()?;
    let Some(commit) = rev.and_then(|o| String::from_utf8(o).ok()) else {
        return Some(None);
    };
    let status = run_git_guarded(
        worktree,
        &["status", "--porcelain", "--untracked-files=no"],
        watch,
    )?;
    watch.refresh()?;
    let Some(status) = status else {
        return Some(None);
    };
    Some(Some(serde_json::json!({
        "commit": commit.trim(),
        "changed": !status.is_empty(),
    })))
}

fn checked_worktree(raw: &str, confine: &Confine) -> Option<PathBuf> {
    let run = fs::canonicalize(raw).ok()?;
    let hidden = confine.hidden_now();
    let overlaps = hidden
        .iter()
        .any(|h| run.starts_with(h) || h.starts_with(&run));
    (run.is_dir() && run.parent().is_some() && !overlaps).then_some(run)
}

fn runner_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // Cargo integration tests run under `target/<profile>/deps/<test>-*` where libtest owns
    // `main`; resolve `ONEIRON_PROGRAM` or sibling `host-node` only there so standalone binaries
    // and examples always re-enter `std::env::current_exe()`.
    let is_cargo_test = exe.parent().and_then(Path::file_name) == Some(OsStr::new("deps"));
    if is_cargo_test {
        if let Some(program) = std::env::var_os("ONEIRON_PROGRAM").map(PathBuf::from)
            && program.is_file()
        {
            return Some(program);
        }
        if exe.file_name().and_then(OsStr::to_str).is_some_and(|name| {
            name.starts_with("native_stop-") || name.starts_with("fenced_stop_with_host-")
        }) && let Some(node) = exe
            .parent()
            .and_then(Path::parent)
            .map(|dir| dir.join("host-node"))
            && node.is_file()
        {
            return Some(node);
        }
    }
    Some(exe)
}

struct RunFiles {
    tag: String,
    out: PathBuf,
    err: PathBuf,
    scratch: Option<PathBuf>,
}

impl RunFiles {
    fn prepare(act: Id) -> Self {
        let seq = RUN_SEQ.fetch_add(1, Ordering::Relaxed);
        let tag = format!("{}-{}-{seq}", act.to_hex(), std::process::id());
        let tmp = std::env::temp_dir();
        Self {
            out: tmp.join(format!("host-node-native-{tag}.out")),
            err: tmp.join(format!("host-node-native-{tag}.err")),
            tag,
            scratch: None,
        }
    }
}

impl Drop for RunFiles {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.out);
        let _ = fs::remove_file(&self.err);
        if let Some(scratch) = &self.scratch {
            let _ = fs::remove_dir_all(scratch);
        }
    }
}

fn build_command(
    port: &ProcessPort,
    runner: Option<&Path>,
    worktree: &Path,
    asked: &Asked,
    files: &mut RunFiles,
) -> Option<(Command, Option<OwnedFd>)> {
    let out_file = File::create(&files.out).ok()?;
    let err_file = File::create(&files.err).ok()?;
    let fenced = asked.fenced && !asked.owners;
    let (mut command, host_death_wr) = match (runner, asked.owners, fenced) {
        (_, true, _) => {
            let mut command = Command::new("sh");
            command.args(["-c", &asked.command]);
            command.stdin(Stdio::null());
            (command, None)
        }
        (Some(runner), false, true) => {
            // Preserve the exact fenced carriage used by `ProcessPort` (`git`, port-owned
            // doors/keys, validated read-only toolchain parts, and an isolated per-run `/tmp`
            // scratch removed on drop).
            let mut carried = port.carriage(&asked.env, &asked.actor);
            for tool in process::toolchain(&asked.env, &port.confine.hidden_now()) {
                carried.push_str(&format!(" tool:{}", tool.display()));
            }
            let scratch = process::scratch_given(&asked.env, worktree).or_else(|| {
                let made =
                    std::env::temp_dir().join(format!("host-node-native-scratch-{}", files.tag));
                fs::DirBuilder::new().mode(0o700).create(&made).ok()?;
                files.scratch = Some(made.clone());
                fs::canonicalize(made)
                    .ok()
                    .filter(|s| !s.to_string_lossy().contains(char::is_whitespace))
            });
            if let Some(scratch) = scratch {
                carried.push_str(&format!(" tmp:{}", scratch.display()));
            }
            let pairs: Vec<String> = asked
                .env
                .iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect();
            let mut command = Command::new(runner);
            command.args(["sandbox-run", "--sh"]);
            // On Linux `NATIVE_WATCH` reads `/proc` to give the guest tree its two-second
            // `SIGTERM` grace on controller loss; `--host-fd 0` would revoke the guest at once.
            // Off Linux (macOS), `/proc` is absent so `--host-fd 0` stays in place.
            #[cfg(target_os = "linux")]
            let (host_stdin, host_wr) = (Stdio::null(), None);
            #[cfg(not(target_os = "linux"))]
            let (host_stdin, host_wr) = {
                let (host_rd, host_wr) = crate::sandbox_run::make_host_death_pipe().ok()?;
                command.args(["--host-fd", "0"]);
                (Stdio::from(host_rd), Some(host_wr))
            };
            if port.disclaim_responsibility() {
                command.arg("--disclaim-responsibility");
            }
            command.args(["--keep", &asked.keep.to_string(), "--carry", &carried]);
            if !asked.admit.trim().is_empty() {
                command.args(["--admit", asked.admit.trim()]);
            }
            command.arg(worktree).arg(&asked.command).args(&pairs);
            command.stdin(host_stdin);
            (command, host_wr)
        }
        (None, false, true) => return None,
        (_, false, false) => {
            let mut command = Command::new(BWRAP);
            command.args(
                port.confine
                    .args("sh", &["-c", &asked.command], Some(worktree)),
            );
            command.stdin(Stdio::null());
            (command, None)
        }
    };
    command
        .current_dir(worktree)
        .stdout(out_file)
        .stderr(err_file)
        .process_group(0);
    if !fenced {
        for (name, value) in &asked.env {
            command.env(name, value);
        }
        if let Some(runner) = runner {
            command.env("ONEIRON_PROGRAM", runner);
        }
    }
    close_extra_fds(&mut command);
    Some((command, host_death_wr))
}

// Detached single-flight reader thread so a blocked or panicking `read` closure can never delay a
// deadline, TERM, KILL, drain or send return.
struct Watch<'a> {
    permit: &'a Permit,
    request: mpsc::Sender<()>,
    reply: mpsc::Receiver<Option<Instant>>,
    in_flight: Option<Instant>,
    read_stopped: bool,
}

impl<'a> Watch<'a> {
    fn new(permit: &'a Permit) -> Option<Self> {
        let (request, reads) = mpsc::channel();
        let (send, reply) = mpsc::channel();
        let read = permit.read.clone();
        thread::Builder::new()
            .spawn(move || {
                while reads.recv().is_ok() {
                    let result = catch_unwind(AssertUnwindSafe(&*read)).ok().flatten();
                    if send.send(result).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            permit,
            request,
            reply,
            in_flight: None,
            read_stopped: false,
        })
    }

    fn refresh(&mut self) -> Option<Instant> {
        let until = self.permit.lock_state().current_until()?;
        let now = Instant::now();
        if now >= until {
            self.permit.revoke();
            return None;
        }
        let started = match self.in_flight {
            Some(t) => t,
            None => {
                if self.request.send(()).is_err() {
                    self.read_stopped = true;
                    self.permit.revoke();
                    return None;
                }
                let t = Instant::now();
                self.in_flight = Some(t);
                t
            }
        };
        let fresh_limit = started + FRESH_READ_LIMIT;
        let limit = until.min(fresh_limit);
        let wait = limit.saturating_duration_since(Instant::now());
        match self.reply.recv_timeout(wait) {
            Ok(Some(cutoff)) => {
                self.in_flight = None;
                let mut state = self.permit.lock_state();
                state.tighten(cutoff);
                let current = state.current_deadline();
                if state.revoked || Instant::now() >= current {
                    state.revoked = true;
                    return None;
                }
                Some(current)
            }
            Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                self.in_flight = None;
                self.read_stopped = true;
                self.permit.revoke();
                None
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if limit < fresh_limit {
                    while Instant::now() < until {
                        thread::sleep(Duration::from_millis(1));
                    }
                }
                self.read_stopped = true;
                self.permit.revoke();
                None
            }
        }
    }

    fn poll_grace_cutoff(&mut self, kill_at: Instant, poll_read: bool) -> Instant {
        let mut limit = kill_at.min(self.permit.current_deadline());
        if !poll_read || self.read_stopped {
            return limit;
        }
        if self.in_flight.is_none() {
            if self.request.send(()).is_err() {
                self.read_stopped = true;
                return limit;
            }
            self.in_flight = Some(Instant::now());
        }
        match self.reply.try_recv() {
            Ok(Some(cutoff)) => {
                self.in_flight = None;
                let mut state = self.permit.lock_state();
                state.tighten(cutoff);
                limit = limit.min(state.current_deadline());
            }
            Ok(None) | Err(mpsc::TryRecvError::Disconnected) => {
                self.in_flight = None;
                self.read_stopped = true;
            }
            Err(mpsc::TryRecvError::Empty) => {
                if self
                    .in_flight
                    .is_some_and(|t| t.elapsed() >= FRESH_READ_LIMIT)
                {
                    self.read_stopped = true;
                }
            }
        }
        limit
    }
}

struct GraceState {
    start: Instant,
    kill_at: Instant,
    stopped_inits: BTreeMap<u32, NsId>,
    initial_pids: Option<BTreeSet<u32>>,
    first_seen: BTreeMap<u32, Instant>,
    termed: BTreeMap<u32, Instant>,
    host_termed_tokens: BTreeSet<u64>,
    host_termed: bool,
}

impl GraceState {
    fn new(start: Instant, kill_at: Instant) -> Self {
        Self {
            start,
            kill_at,
            stopped_inits: BTreeMap::new(),
            initial_pids: None,
            first_seen: BTreeMap::new(),
            termed: BTreeMap::new(),
            host_termed_tokens: BTreeSet::new(),
            host_termed: false,
        }
    }

    fn resume_inits(&mut self) {
        for (pid, ns) in std::mem::take(&mut self.stopped_inits) {
            signal_in_ns(pid, ns, SIGCONT);
        }
    }
}

struct TrackedHost {
    token: u64,
    fd: OwnedFd,
}

impl TrackedHost {
    fn new(fd: OwnedFd) -> Self {
        Self {
            token: RUN_SEQ.fetch_add(1, Ordering::Relaxed),
            fd,
        }
    }
}

fn host_stop_complete(root_reaped: bool, tracked_empty: bool, pgid_is_alive: bool) -> bool {
    root_reaped && tracked_empty && !pgid_is_alive
}

struct RunningChild {
    child: Option<Child>,
    root_pgid: u32,
    pidfd: Option<OwnedFd>,
    watcher: Option<Child>,
    _host_death_wr: Option<OwnedFd>,
    host_ns: Option<NsId>,
    tracked_host: BTreeMap<u32, TrackedHost>,
    seen_ns: BTreeMap<NsId, File>,
}

impl RunningChild {
    fn start(
        mut child: Child,
        watcher_cap_ms: u64,
        host_death_wr: Option<OwnedFd>,
    ) -> Option<Self> {
        let pid = child.id();
        let pidfd = open_pidfd(pid);
        let Ok(watcher) = spawn_native_watcher(pid, watcher_cap_ms) else {
            signal_group(pid, SIGKILL);
            let _ = child.wait();
            return None;
        };
        Some(Self {
            child: Some(child),
            root_pgid: pid,
            pidfd,
            watcher: Some(watcher),
            _host_death_wr: host_death_wr,
            host_ns: ns_of_pid(std::process::id()),
            tracked_host: BTreeMap::new(),
            seen_ns: BTreeMap::new(),
        })
    }

    fn stop_watcher(&mut self) {
        if let Some(mut watcher) = self.watcher.take() {
            let _ = watcher.kill();
            let _ = watcher.wait();
        }
    }

    fn scan_tree(&mut self) {
        self.scan_tree_inner(self.child.is_none());
    }

    fn scan_tree_including_pgid(&mut self) {
        self.scan_tree_inner(true);
    }

    fn scan_tree_inner(&mut self, include_pgid: bool) {
        prune_tracked_host(&mut self.tracked_host);
        let root_pid = self.child.as_ref().map(Child::id);
        if let Some(root) = root_pid {
            track_host_descendants_from(root, self.host_ns, &mut self.tracked_host);
            collect_child_namespaces(root, self.host_ns, &mut self.seen_ns);
        }
        if include_pgid && self.seen_ns.is_empty() {
            track_host_pgid_members(
                self.root_pgid,
                root_pid,
                self.host_ns,
                &mut self.tracked_host,
            );
        }
        let tracked: Vec<u32> = self
            .tracked_host
            .iter()
            .filter_map(|(&pid, entry)| (!pidfd_exited(&entry.fd)).then_some(pid))
            .collect();
        for pid in tracked {
            track_host_descendants_from(pid, self.host_ns, &mut self.tracked_host);
            collect_child_namespaces(pid, self.host_ns, &mut self.seen_ns);
        }
        prune_tracked_host(&mut self.tracked_host);
    }

    fn wait_or_cancel(
        &mut self,
        watch: &mut Watch<'_>,
        permit: &Permit,
        mut schedule: DeadlineSchedule,
    ) -> Option<ExitStatus> {
        loop {
            self.scan_tree();
            match self.child.as_mut()?.try_wait() {
                Ok(Some(status)) => {
                    self.child = None;
                    self.drain_all();
                    self.stop_watcher();
                    return Some(status);
                }
                Ok(None) => {}
                Err(_) => {
                    permit.revoke();
                    let kill_at = (Instant::now() + GRACE).min(permit.current_deadline());
                    self.terminate_and_drain(kill_at, watch, false);
                    return None;
                }
            }
            if Instant::now() >= schedule.term_at {
                permit.revoke();
                self.terminate_and_drain(schedule.until, watch, true);
                return None;
            }
            let Some(until) = watch.refresh() else {
                permit.revoke();
                let kill_at = (Instant::now() + GRACE).min(permit.current_deadline());
                self.terminate_and_drain(kill_at, watch, false);
                return None;
            };
            let now = Instant::now();
            schedule.tighten(now, until);
            if now >= schedule.term_at {
                permit.revoke();
                self.terminate_and_drain(schedule.until, watch, true);
                return None;
            }
            let left = schedule.term_at.saturating_duration_since(now);
            wait_pidfd(&self.pidfd, left.min(POLL));
        }
    }

    fn terminate_and_drain(&mut self, kill_at: Instant, watch: &mut Watch<'_>, poll_read: bool) {
        let pid = self.root_pgid;
        if self.child.is_none()
            && self.seen_ns.is_empty()
            && self.host_descendants_empty()
            && !pgid_alive(pid)
        {
            self.drain_all();
            self.stop_watcher();
            return;
        }
        self.scan_tree_including_pgid();
        let mut grace = GraceState::new(Instant::now(), kill_at);
        self.step_grace(pid, &mut grace);
        if !self.wait_grace(pid, &mut grace, watch, poll_read) {
            self.force_kill(pid);
        } else {
            grace.resume_inits();
        }
        self.drain_all();
        self.stop_watcher();
    }

    fn step_grace(&mut self, pid: u32, grace: &mut GraceState) {
        if step_guest_term(&self.seen_ns, grace) {
            return;
        }
        if !grace.host_termed {
            signal_group(pid, SIGTERM);
            signal_tracked_host(&self.tracked_host, &mut grace.host_termed_tokens, SIGTERM);
            grace.host_termed = true;
        } else {
            signal_tracked_host(&self.tracked_host, &mut grace.host_termed_tokens, SIGTERM);
        }
    }

    fn is_drained_during_grace(&mut self, pid: u32) -> bool {
        let root_reaped = self.try_reap();
        if !root_reaped {
            return false;
        }
        host_stop_complete(true, self.host_descendants_empty(), pgid_alive(pid))
    }

    fn wait_grace(
        &mut self,
        pid: u32,
        grace: &mut GraceState,
        watch: &mut Watch<'_>,
        poll_read: bool,
    ) -> bool {
        loop {
            grace.kill_at = watch.poll_grace_cutoff(grace.kill_at, poll_read);
            if Instant::now() >= grace.kill_at {
                break;
            }
            self.scan_tree_including_pgid();
            if self.is_drained_during_grace(pid) {
                return true;
            }
            self.step_grace(pid, grace);
            let left = grace.kill_at.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            if self.child.is_some() {
                wait_pidfd(&self.pidfd, left.min(KILL_POLL));
            } else {
                thread::sleep(left.min(KILL_POLL));
            }
        }
        self.scan_tree_including_pgid();
        self.is_drained_during_grace(pid)
    }

    fn host_descendants_empty(&self) -> bool {
        self.tracked_host
            .values()
            .all(|entry| pidfd_exited(&entry.fd))
    }

    fn force_kill(&mut self, pid: u32) {
        self.scan_tree_including_pgid();
        // Kill guest PID 1 first (SIGKILL overrides SIGSTOP immediately) so Linux atomically ends
        // the entire namespace and `wait_on` / `sandbox-run` reap cleanly without orphaned zombies.
        kill_all_in_namespaces(&self.seen_ns);
        let reap_until = Instant::now() + REAP_GRACE;
        while !self.seen_ns.is_empty() && Instant::now() < reap_until {
            self.scan_tree_including_pgid();
            if self.is_drained_during_grace(pid) {
                return;
            }
            kill_all_in_namespaces(&self.seen_ns);
            let left = reap_until.saturating_duration_since(Instant::now());
            if self.child.is_some() {
                wait_pidfd(&self.pidfd, left.min(Duration::from_millis(5)));
            } else {
                thread::sleep(left.min(Duration::from_millis(5)));
            }
        }
        self.scan_tree_including_pgid();
        kill_all_in_namespaces(&self.seen_ns);
        kill_tracked_children(&self.tracked_host);
        signal_group(pid, SIGKILL);
        if let Some(mut child) = self.child.take() {
            let _ = child.wait();
        }
    }

    fn drain_pgid(&mut self) {
        let mut zombie_only_since: Option<Instant> = None;
        while pgid_alive(self.root_pgid) {
            if let Some(child) = self.child.as_mut()
                && matches!(child.try_wait(), Ok(Some(_)))
            {
                self.child = None;
            }
            self.scan_tree_including_pgid();
            kill_tracked_children(&self.tracked_host);
            signal_group(self.root_pgid, SIGKILL);
            drain_tracked_children(&mut self.tracked_host);
            reap_pgid_zombies(self.root_pgid, self.host_ns);
            if !pgid_alive(self.root_pgid) {
                return;
            }
            if !pgid_has_non_zombie(self.root_pgid) {
                let since = *zombie_only_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= ZOMBIE_DRAIN_CAP {
                    return;
                }
            } else {
                zombie_only_since = None;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn drain_all(&mut self) {
        self.scan_tree_including_pgid();
        drain_namespaces(&self.seen_ns);
        drain_tracked_children(&mut self.tracked_host);
        self.drain_pgid();
        drain_tracked_children(&mut self.tracked_host);
        drain_namespaces(&self.seen_ns);
    }

    fn try_reap(&mut self) -> bool {
        let Some(child) = self.child.as_mut() else {
            return true;
        };
        if matches!(child.try_wait(), Ok(Some(_))) {
            self.child = None;
            return true;
        }
        false
    }
}

impl Drop for RunningChild {
    fn drop(&mut self) {
        if self.child.is_some() || !self.host_descendants_empty() || pgid_alive(self.root_pgid) {
            self.force_kill(self.root_pgid);
        }
        self.drain_all();
        self.stop_watcher();
    }
}

fn spawn_native_watcher(pgid: u32, max_lifetime_ms: u64) -> std::io::Result<Child> {
    let sh = if Path::new("/bin/sh").exists() {
        "/bin/sh"
    } else {
        "sh"
    };
    let mut command = Command::new(sh);
    command
        .args([
            "-c",
            NATIVE_WATCH,
            "sh",
            &pgid.to_string(),
            &max_lifetime_ms.to_string(),
        ])
        .current_dir("/")
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    close_extra_fds(&mut command);
    command.spawn()
}

#[cfg(target_os = "linux")]
fn close_extra_fds(command: &mut Command) {
    #[allow(unsafe_code)]
    // SAFETY: `close_range` is a raw syscall with scalar arguments only (no allocation or locks).
    unsafe {
        command.pre_exec(|| {
            syscall(
                SYS_CLOSE_RANGE,
                3 as c_long,
                u32::MAX as c_long,
                CLOSE_RANGE_CLOEXEC,
            );
            Ok(())
        });
    }
}

#[cfg(not(target_os = "linux"))]
fn close_extra_fds(command: &mut Command) {
    let highest = fs::read_dir("/dev/fd")
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse::<i32>().ok())
        .map(|fd| fd + 1)
        .max()
        .unwrap_or(256);
    let fd_limit = highest.saturating_add(64).clamp(1024, 65536);
    #[allow(unsafe_code)]
    // SAFETY: POSIX `fcntl(F_SETFD, FD_CLOEXEC)` is async-signal-safe and takes scalar arguments
    // only (no allocation or locks); Rust's internal exec error pipe stays open until `exec`.
    unsafe {
        command.pre_exec(move || {
            for fd in 3..fd_limit {
                let _ = libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
            }
            Ok(())
        });
    }
}

fn ns_of_pid(pid: u32) -> Option<NsId> {
    let meta = fs::metadata(format!("/proc/{pid}/ns/pid")).ok()?;
    Some(NsId {
        dev: meta.dev(),
        ino: meta.ino(),
    })
}

fn parse_hex_mask(line: &str) -> u64 {
    line.split_whitespace()
        .nth(1)
        .and_then(|hex| u64::from_str_radix(hex, 16).ok())
        .unwrap_or(0)
}

fn parse_last_u32(line: &str) -> Option<u32> {
    line.split_whitespace().last().and_then(|s| s.parse().ok())
}

fn proc_status(pid: u32) -> Option<ProcStatus> {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let mut parsed = ProcStatus {
        ns_pid: 0,
        ns_pgid: None,
        ns_sid: None,
        ppid: 0,
        zombie: false,
        handles_term: false,
    };
    let mut term_mask = 0u64;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("State:") {
            let code = rest.trim_start();
            parsed.zombie = code.starts_with('Z') || code.starts_with('X');
        } else if line.starts_with("PPid:") {
            parsed.ppid = parse_last_u32(line).unwrap_or(0);
        } else if line.starts_with("NSpid:") {
            parsed.ns_pid = parse_last_u32(line).unwrap_or(0);
        } else if line.starts_with("NSpgid:") {
            parsed.ns_pgid = parse_last_u32(line);
        } else if line.starts_with("NSsid:") {
            parsed.ns_sid = parse_last_u32(line);
        } else if line.starts_with("SigCgt:")
            || line.starts_with("SigIgn:")
            || line.starts_with("SigBlk:")
        {
            term_mask |= parse_hex_mask(line);
        }
    }
    parsed.handles_term = (term_mask & SIGTERM_MASK) != 0;
    Some(parsed)
}

fn ppid_of(pid: u32) -> Option<u32> {
    proc_status(pid).map(|st| st.ppid)
}

fn is_descendant_of(mut pid: u32, root: u32) -> bool {
    for _ in 0..32 {
        if pid == root {
            return true;
        }
        let Some(parent) = ppid_of(pid) else {
            return false;
        };
        if parent == 0 || parent == pid {
            return false;
        }
        pid = parent;
    }
    false
}

fn direct_children(pid: u32) -> Vec<u32> {
    let Ok(tasks) = fs::read_dir(format!("/proc/{pid}/task")) else {
        return Vec::new();
    };
    let mut kids = Vec::new();
    for entry in tasks.flatten() {
        let Ok(text) = fs::read_to_string(entry.path().join("children")) else {
            continue;
        };
        kids.extend(
            text.split_whitespace()
                .filter_map(|w| w.parse::<u32>().ok()),
        );
    }
    kids
}

struct ProcStatBasic {
    zombie: bool,
    ppid: u32,
    pgrp: u32,
}

fn proc_stat_basic(pid: u32) -> Option<ProcStatBasic> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, rest) = stat.rsplit_once(") ")?;
    let mut fields = rest.split_whitespace();
    let state = fields.next()?;
    let ppid = fields.next()?.parse::<u32>().ok()?;
    let pgrp = fields.next()?.parse::<u32>().ok()?;
    Some(ProcStatBasic {
        zombie: state.starts_with('Z') || state.starts_with('X'),
        ppid,
        pgrp,
    })
}

fn prune_tracked_host(tracked: &mut BTreeMap<u32, TrackedHost>) {
    tracked.retain(|_, entry| {
        if pidfd_exited(&entry.fd) {
            reap_pidfd(&entry.fd);
            false
        } else {
            true
        }
    });
}

fn track_host_descendants_from(
    root: u32,
    host_ns: Option<NsId>,
    tracked: &mut BTreeMap<u32, TrackedHost>,
) {
    let mut visited = BTreeSet::new();
    let mut queue = direct_children(root);
    while let Some(pid) = queue.pop() {
        if !visited.insert(pid) {
            continue;
        }
        let same_ns = host_ns.is_none() || ns_of_pid(pid) == host_ns;
        if !same_ns {
            continue;
        }
        let needs_open = match tracked.get(&pid) {
            Some(existing) if !pidfd_exited(&existing.fd) => false,
            Some(existing) => {
                reap_pidfd(&existing.fd);
                tracked.remove(&pid);
                true
            }
            None => true,
        };
        if needs_open
            && let Some(pfd) = open_pidfd(pid)
            && is_descendant_of(pid, root)
            && !pidfd_exited(&pfd)
        {
            tracked.insert(pid, TrackedHost::new(pfd));
        }
        queue.extend(direct_children(pid));
    }
}

#[cfg(all(test, target_os = "linux"))]
fn track_host_descendants(
    root: u32,
    host_ns: Option<NsId>,
    tracked: &mut BTreeMap<u32, TrackedHost>,
) {
    prune_tracked_host(tracked);
    track_host_descendants_from(root, host_ns, tracked);
}

fn track_host_pgid_members(
    pgid: u32,
    exclude_root: Option<u32>,
    host_ns: Option<NsId>,
    tracked: &mut BTreeMap<u32, TrackedHost>,
) {
    if !pgid_alive(pgid) {
        return;
    }
    let Ok(entries) = fs::read_dir("/proc") else {
        return;
    };
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        if exclude_root == Some(pid) {
            continue;
        }
        let Some(st) = proc_stat_basic(pid) else {
            continue;
        };
        if st.pgrp != pgid || st.zombie {
            continue;
        }
        let same_ns = host_ns.is_none() || ns_of_pid(pid) == host_ns;
        if !same_ns {
            continue;
        }
        let needs_open = match tracked.get(&pid) {
            Some(existing) if !pidfd_exited(&existing.fd) => false,
            Some(existing) => {
                reap_pidfd(&existing.fd);
                tracked.remove(&pid);
                true
            }
            None => true,
        };
        if needs_open
            && let Some(pfd) = open_pidfd(pid)
            && proc_stat_basic(pid).is_some_and(|cur| cur.pgrp == pgid && !cur.zombie)
            && (host_ns.is_none() || ns_of_pid(pid) == host_ns)
            && !pidfd_exited(&pfd)
        {
            tracked.insert(pid, TrackedHost::new(pfd));
        }
    }
}

fn pgid_has_non_zombie(pgid: u32) -> bool {
    let Ok(entries) = fs::read_dir("/proc") else {
        return false;
    };
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        if proc_stat_basic(pid).is_some_and(|st| st.pgrp == pgid && !st.zombie) {
            return true;
        }
    }
    false
}

fn reap_pgid_zombies(pgid: u32, host_ns: Option<NsId>) {
    if !pgid_alive(pgid) {
        return;
    }
    let me = std::process::id();
    let Ok(entries) = fs::read_dir("/proc") else {
        return;
    };
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        let Some(st) = proc_stat_basic(pid) else {
            continue;
        };
        if st.pgrp != pgid || !st.zombie || st.ppid != me {
            continue;
        }
        if host_ns.is_some() && ns_of_pid(pid) != host_ns {
            continue;
        }
        let Some(pfd) = open_pidfd(pid) else {
            continue;
        };
        if proc_stat_basic(pid).is_some_and(|cur| cur.pgrp == pgid && cur.zombie && cur.ppid == me)
            && (host_ns.is_none() || ns_of_pid(pid) == host_ns)
        {
            reap_pidfd(&pfd);
        }
    }
}

fn pin_descendant_ns(pid: u32, root: u32, host_ns: Option<NsId>, seen: &mut BTreeMap<NsId, File>) {
    let Some(pfd) = open_pidfd(pid) else {
        return;
    };
    if !is_descendant_of(pid, root) {
        return;
    }
    let Ok(fd) = File::open(format!("/proc/{pid}/ns/pid")) else {
        return;
    };
    let Ok(meta) = fd.metadata() else {
        return;
    };
    let id = NsId {
        dev: meta.dev(),
        ino: meta.ino(),
    };
    if host_ns.is_some_and(|host| id != host) && !seen.contains_key(&id) && !pidfd_exited(&pfd) {
        seen.insert(id, fd);
    }
}

fn collect_child_namespaces(root: u32, host_ns: Option<NsId>, seen: &mut BTreeMap<NsId, File>) {
    let mut visited = BTreeSet::new();
    let mut queue = vec![root];
    while let Some(pid) = queue.pop() {
        if !visited.insert(pid) {
            continue;
        }
        if pid != root {
            pin_descendant_ns(pid, root, host_ns, seen);
        }
        queue.extend(direct_children(pid));
    }
}

fn processes_in_namespaces(namespaces: &BTreeMap<NsId, File>) -> Vec<GuestProc> {
    if namespaces.is_empty() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        let Some(ns) = ns_of_pid(pid) else {
            continue;
        };
        if !namespaces.contains_key(&ns) {
            continue;
        }
        let Some(st) = proc_status(pid) else {
            continue;
        };
        found.push(GuestProc {
            pid,
            inner_pid: st.ns_pid,
            ns_pgid: st.ns_pgid,
            ns_sid: st.ns_sid,
            ppid: st.ppid,
            ns,
            zombie: st.zombie,
            handles_term: st.handles_term,
        });
    }
    found
}

fn nearest_trapper_ancestor(
    mut pid: u32,
    ppids: &BTreeMap<u32, u32>,
    trappers: &BTreeSet<u32>,
) -> Option<u32> {
    for _ in 0..16 {
        let parent = *ppids.get(&pid)?;
        if trappers.contains(&parent) {
            return Some(parent);
        }
        if parent == pid {
            return None;
        }
        pid = parent;
    }
    None
}

fn is_escaped_proc(p: &GuestProc, init_pids: &BTreeSet<u32>, root: Option<&GuestProc>) -> bool {
    let diff_sid = root
        .and_then(|r| r.ns_sid)
        .is_some_and(|sid| p.ns_sid.is_some_and(|s| s != sid));
    let diff_pgid = root
        .and_then(|r| r.ns_pgid)
        .is_some_and(|pgid| p.ns_pgid.is_some_and(|g| g != pgid));
    init_pids.contains(&p.ppid) || diff_sid || diff_pgid
}

fn should_signal_later(
    proc: &GuestProc,
    initial_pids: &BTreeSet<u32>,
    init_pids: &BTreeSet<u32>,
    root: Option<&GuestProc>,
    ppids: &BTreeMap<u32, u32>,
    trappers: &BTreeSet<u32>,
    first_seen: &mut BTreeMap<u32, Instant>,
    termed: &BTreeMap<u32, Instant>,
    elapsed: Duration,
) -> bool {
    if termed.contains_key(&proc.pid) {
        return false;
    }
    let anc = nearest_trapper_ancestor(proc.pid, ppids, trappers);
    if initial_pids.contains(&proc.pid) {
        if let Some(anc) = anc {
            let ready = termed
                .get(&anc)
                .is_some_and(|at| at.elapsed() >= PHASE_WAIT);
            return ready || elapsed >= Duration::from_millis(100);
        }
        return true;
    }
    // Newly spawned process after cancellation started: give non-escaped children of an already
    // signalled trapper a bounded cleanup grace so cooperative trap helpers finish, while still
    // unblocking any foreground command forked right as TERM arrived.
    if let Some(anc) = anc
        && termed.contains_key(&anc)
        && !is_escaped_proc(proc, init_pids, root)
    {
        let seen = *first_seen.entry(proc.pid).or_insert_with(Instant::now);
        return seen.elapsed() >= CLEANUP_GRACE;
    }
    true
}

fn step_guest_term(namespaces: &BTreeMap<NsId, File>, grace: &mut GraceState) -> bool {
    let mut procs = processes_in_namespaces(namespaces);
    let inits: Vec<(u32, NsId)> = procs
        .iter()
        .filter(|p| p.inner_pid == 1 && !p.zombie)
        .map(|p| (p.pid, p.ns))
        .collect();
    let workers: Vec<GuestProc> = procs
        .iter()
        .copied()
        .filter(|p| p.inner_pid > 1 && !p.zombie)
        .collect();
    if workers.is_empty() {
        grace.resume_inits();
        return grace.initial_pids.is_some();
    }
    let init_pids: BTreeSet<u32> = inits.iter().map(|&(pid, _)| pid).collect();
    let root = workers.iter().find(|p| p.inner_pid == 2);
    let trappers: BTreeSet<u32> = workers
        .iter()
        .filter(|p| p.handles_term)
        .map(|p| p.pid)
        .collect();
    let ppids: BTreeMap<u32, u32> = workers.iter().map(|p| (p.pid, p.ppid)).collect();
    if grace.initial_pids.is_none() {
        // Phase 0: freeze guest PID 1 so an early parent exit never causes the kernel to SIGKILL
        // redirected/escaped descendants before their 2 s grace window.
        for (init_pid, ns) in inits {
            signal_in_ns(init_pid, ns, SIGSTOP);
            grace.stopped_inits.insert(init_pid, ns);
        }
        grace.initial_pids = Some(workers.iter().map(|p| p.pid).collect());
        // Phase 1: terminate untrapped wrappers/processes with no trapping ancestor FIRST so a
        // wrapper shell can never execute subsequent lines once its trapping child exits.
        let mut phase1 = Vec::new();
        let mut untrapped: Vec<GuestProc> = workers
            .iter()
            .copied()
            .filter(|p| {
                !p.handles_term && nearest_trapper_ancestor(p.pid, &ppids, &trappers).is_none()
            })
            .collect();
        untrapped.sort_by_key(|p| p.inner_pid);
        for proc in untrapped {
            signal_in_ns(proc.pid, proc.ns, SIGTERM);
            grace.termed.insert(proc.pid, Instant::now());
            phase1.push((proc.pid, proc.ns));
        }
        if !phase1.is_empty() {
            let wait_until = (Instant::now() + PHASE_WAIT).min(grace.kill_at);
            while Instant::now() < wait_until {
                let any_alive = phase1.iter().any(|&(pid, ns)| {
                    ns_of_pid(pid) == Some(ns) && proc_status(pid).is_some_and(|st| !st.zombie)
                });
                if !any_alive {
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
        }
        // Phase 2: deliver SIGTERM to all trapping processes (deepest-first).
        let mut trap_procs: Vec<GuestProc> =
            workers.iter().copied().filter(|p| p.handles_term).collect();
        trap_procs.sort_by(|a, b| b.inner_pid.cmp(&a.inner_pid));
        for proc in trap_procs {
            signal_in_ns(proc.pid, proc.ns, SIGTERM);
            grace.termed.insert(proc.pid, Instant::now());
        }
        return true;
    }
    let Some(initial_pids) = grace.initial_pids.as_ref() else {
        return true;
    };
    procs.sort_by(|a, b| {
        b.handles_term.cmp(&a.handles_term).then_with(|| {
            if a.handles_term {
                b.inner_pid.cmp(&a.inner_pid)
            } else {
                a.inner_pid.cmp(&b.inner_pid)
            }
        })
    });
    let elapsed = grace.start.elapsed();
    for proc in procs {
        if proc.inner_pid <= 1 || proc.zombie {
            continue;
        }
        if should_signal_later(
            &proc,
            initial_pids,
            &init_pids,
            root,
            &ppids,
            &trappers,
            &mut grace.first_seen,
            &grace.termed,
            elapsed,
        ) {
            signal_in_ns(proc.pid, proc.ns, SIGTERM);
            grace.termed.insert(proc.pid, Instant::now());
        }
    }
    true
}

fn signal_tracked_host(tracked: &BTreeMap<u32, TrackedHost>, termed: &mut BTreeSet<u64>, sig: i32) {
    for entry in tracked.values() {
        if !termed.contains(&entry.token) && !pidfd_exited(&entry.fd) {
            pidfd_signal(&entry.fd, sig);
            termed.insert(entry.token);
        }
    }
}

fn kill_all_in_namespaces(namespaces: &BTreeMap<NsId, File>) {
    let mut procs = processes_in_namespaces(namespaces);
    // Kill guest PID 1 first so Linux immediately disables further forks in that namespace.
    procs.sort_by_key(|p| p.inner_pid);
    for proc in procs {
        if !proc.zombie {
            signal_in_ns(proc.pid, proc.ns, SIGKILL);
        }
    }
}

fn kill_tracked_children(tracked: &BTreeMap<u32, TrackedHost>) {
    for entry in tracked.values() {
        if !pidfd_exited(&entry.fd) {
            pidfd_signal(&entry.fd, SIGKILL);
        }
    }
}

fn drain_tracked_children(tracked: &mut BTreeMap<u32, TrackedHost>) {
    kill_tracked_children(tracked);
    for entry in tracked.values() {
        loop {
            reap_pidfd(&entry.fd);
            if pidfd_exited(&entry.fd) {
                reap_pidfd(&entry.fd);
                break;
            }
            pidfd_signal(&entry.fd, SIGKILL);
            wait_pidfd_ref(&entry.fd, Duration::from_millis(10));
        }
    }
    prune_tracked_host(tracked);
}

fn drain_namespaces(namespaces: &BTreeMap<NsId, File>) {
    if namespaces.is_empty() {
        return;
    }
    let me = std::process::id();
    let mut foreign_zombie_since: Option<Instant> = None;
    loop {
        let mut live = processes_in_namespaces(namespaces);
        if live.is_empty() {
            return;
        }
        live.sort_by_key(|p| p.inner_pid);
        let mut any_non_zombie = false;
        let mut any_own_zombie = false;
        for proc in live {
            if proc.zombie && proc.ppid == me {
                any_own_zombie = true;
                if ns_of_pid(proc.pid) == Some(proc.ns) {
                    reap_specific(proc.pid);
                }
            } else if !proc.zombie {
                any_non_zombie = true;
                signal_in_ns(proc.pid, proc.ns, SIGKILL);
            }
        }
        if any_non_zombie || any_own_zombie {
            foreign_zombie_since = None;
        } else {
            let since = *foreign_zombie_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= ZOMBIE_DRAIN_CAP {
                return;
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn signal_in_ns(pid: u32, expected: NsId, sig: i32) {
    let Some(fd) = open_pidfd(pid) else {
        return;
    };
    if ns_of_pid(pid) == Some(expected) {
        pidfd_signal(&fd, sig);
    }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

#[cfg(target_os = "linux")]
#[repr(C, align(8))]
struct SigInfo {
    si_signo: i32,
    si_errno: i32,
    si_code: i32,
    _pad: i32,
    _rest: [u64; 14],
}

unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
    #[allow(clashing_extern_declarations)]
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    fn poll(fds: *mut PollFd, count: libc::nfds_t, timeout: i32) -> i32;
    fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
}

#[cfg(target_os = "linux")]
unsafe extern "C" {
    fn syscall(number: c_long, ...) -> c_long;
    fn waitid(idtype: u32, id: u32, infop: *mut SigInfo, options: i32) -> i32;
}

fn reap_specific(pid: u32) {
    let Ok(pid) = i32::try_from(pid) else {
        return;
    };
    if pid <= 0 {
        return;
    }
    let mut status = 0i32;
    loop {
        #[allow(unsafe_code)]
        // SAFETY: `status` is a valid stack pointer; called only for a verified zombie reparented
        // to this process from this run's pinned namespace.
        let rc = unsafe { waitpid(pid, &raw mut status, WNOHANG) };
        if rc < 0 && std::io::Error::last_os_error().raw_os_error() == Some(EINTR) {
            continue;
        }
        return;
    }
}

#[cfg(target_os = "linux")]
fn reap_pidfd(fd: &OwnedFd) -> bool {
    let Ok(raw) = u32::try_from(fd.as_raw_fd()) else {
        return false;
    };
    loop {
        let mut info = SigInfo {
            si_signo: 0,
            si_errno: 0,
            si_code: 0,
            _pad: 0,
            _rest: [0; 14],
        };
        #[allow(unsafe_code)]
        // SAFETY: `fd` is an open pidfd owned by the caller, and `info` is a valid zero-initialized
        // 128-byte `siginfo_t`; `P_PIDFD` binds reaping strictly to that exact process instance.
        let rc = unsafe { waitid(P_PIDFD, raw, &raw mut info, WEXITED | WNOHANG) };
        if rc < 0 && std::io::Error::last_os_error().raw_os_error() == Some(EINTR) {
            continue;
        }
        return rc == 0 && info.si_signo != 0;
    }
}

#[cfg(not(target_os = "linux"))]
fn reap_pidfd(_fd: &OwnedFd) -> bool {
    false
}

fn pgid_alive(pgid: u32) -> bool {
    let Ok(group) = i32::try_from(pgid) else {
        return false;
    };
    if group <= 0 {
        return false;
    }
    #[allow(unsafe_code)]
    // SAFETY: `kill(-group, 0)` only probes process-group existence without delivering a signal.
    let rc = unsafe { kill(-group, 0) };
    if rc == 0 {
        return true;
    }
    match std::io::Error::last_os_error().raw_os_error() {
        Some(EPERM) => true,
        Some(ESRCH) => false,
        _ => false,
    }
}

#[cfg(target_os = "linux")]
fn open_pidfd(pid: u32) -> Option<OwnedFd> {
    #[allow(unsafe_code)]
    // SAFETY: `pidfd_open` takes a numeric pid and flags (0); on success it returns a fresh
    // file descriptor owned exclusively by this caller.
    let fd = unsafe { syscall(SYS_PIDFD_OPEN, pid as c_long, 0 as c_long) };
    if fd < 0 {
        return None;
    }
    #[allow(unsafe_code)]
    // SAFETY: `fd` is a newly created non-negative file descriptor from `pidfd_open`.
    Some(unsafe { OwnedFd::from_raw_fd(fd as RawFd) })
}

#[cfg(not(target_os = "linux"))]
fn open_pidfd(_pid: u32) -> Option<OwnedFd> {
    None
}

#[cfg(target_os = "linux")]
fn pidfd_exited(fd: &OwnedFd) -> bool {
    let mut pfd = PollFd {
        fd: fd.as_raw_fd(),
        events: POLLIN,
        revents: 0,
    };
    loop {
        #[allow(unsafe_code)]
        // SAFETY: `pfd` points to one valid `PollFd` for the duration of the `poll` call.
        let rc = unsafe { poll(&raw mut pfd, 1, 0) };
        if rc < 0 && std::io::Error::last_os_error().raw_os_error() == Some(EINTR) {
            continue;
        }
        return rc > 0;
    }
}

#[cfg(not(target_os = "linux"))]
fn pidfd_exited(_fd: &OwnedFd) -> bool {
    // Non-Linux has no pidfds; treat any descriptor as not live-tracked so drain loops never hang.
    true
}

#[cfg(target_os = "linux")]
fn pidfd_signal(fd: &OwnedFd, sig: i32) {
    #[allow(unsafe_code)]
    // SAFETY: `fd` is an open pidfd owned by the caller; `siginfo` is null and `flags` is 0.
    unsafe {
        syscall(
            SYS_PIDFD_SEND_SIGNAL,
            fd.as_raw_fd() as c_long,
            sig as c_long,
            0 as c_long,
            0 as c_long,
        );
    }
}

#[cfg(not(target_os = "linux"))]
fn pidfd_signal(_fd: &OwnedFd, _sig: i32) {}

pub(super) fn signal_group(pgid: u32, sig: i32) {
    let Ok(group) = i32::try_from(pgid) else {
        return;
    };
    if group <= 0 {
        return;
    }
    #[allow(unsafe_code)]
    // SAFETY: Called only while `pgid` is an unreaped child leading its own process group.
    unsafe {
        kill(-group, sig);
    }
}

#[cfg(target_os = "linux")]
fn wait_pidfd_ref(fd: &OwnedFd, limit: Duration) {
    let whole = limit.as_millis();
    let rounded = if limit.subsec_nanos() % 1_000_000 != 0 {
        whole.saturating_add(1)
    } else {
        whole
    };
    let ms = i32::try_from(rounded).unwrap_or(i32::MAX);
    let mut pfd = PollFd {
        fd: fd.as_raw_fd(),
        events: POLLIN,
        revents: 0,
    };
    #[allow(unsafe_code)]
    // SAFETY: `pfd` points to one valid `PollFd` for the duration of the `poll` call.
    unsafe {
        poll(&raw mut pfd, 1, ms);
    }
}

#[cfg(not(target_os = "linux"))]
fn wait_pidfd_ref(_fd: &OwnedFd, limit: Duration) {
    thread::sleep(limit.min(Duration::from_millis(10)));
}

fn wait_pidfd(pidfd: &Option<OwnedFd>, limit: Duration) {
    let Some(fd) = pidfd else {
        thread::sleep(limit.min(Duration::from_millis(10)));
        return;
    };
    wait_pidfd_ref(fd, limit);
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;

    fn wire(act: Id, within_ms: Option<u64>) -> Vec<u8> {
        let wire = WireRequest {
            act,
            number: 0,
            destination: "@this-machine".into(),
            method: "POST".into(),
            path: "/program/run".into(),
            query: Vec::new(),
            headers: Vec::new(),
            header: None,
            payload: br#"{"worktree":"/tmp","command":"true","env":[],"keep":4,"fenced":true}"#
                .to_vec(),
            is_look_up: false,
            within_ms,
        };
        postcard::to_allocvec(&wire).unwrap()
    }

    /// The end of a run is the earliest it was ever given, its TERM comes a grace before it, and a permit is of the very
    /// bytes that were admitted.
    #[test]
    fn deadline_tightening_is_monotonic_and_respects_within_ms() {
        let act = Id::of(Purpose::new("test.native_stop.unit"), &[b"act"]);
        let base = Instant::now();
        let at = |ms| base + Duration::from_millis(ms);
        for (deadline, within, first) in [
            (900, None, 900),
            (900, Some(400), 400),
            (300, Some(400), 300),
        ] {
            assert_eq!(
                initial_deadline(&wire(act, within), at(deadline), base),
                at(first)
            );
        }
        let mut state = PermitState {
            until: at(900),
            revoked: false,
            active: false,
        };
        let mut schedule = DeadlineSchedule::new(base, at(20_000));
        for (now, cutoff, until, scheduled) in [
            (0, 5_000, 900, 5_000),
            (10, 700, 700, 700),
            (20, 800, 700, 700),
        ] {
            state.tighten(at(cutoff));
            schedule.tighten(at(now), at(cutoff));
            assert_eq!((state.until, schedule.until), (at(until), at(scheduled)));
            assert!(
                schedule.term_at < schedule.until
                    && schedule.until - schedule.term_at <= DEADLINE_GRACE
            );
        }
        let admitted = wire(act, Some(5_000));
        let read = Arc::new(|| Some(Instant::now() + Duration::from_secs(5)));
        let permit = Permit {
            act,
            admitted_wire: admitted.clone(),
            read,
            state: Mutex::new(PermitState {
                until: at(5_000),
                ..state
            }),
        };
        for changed in 0..admitted.len() {
            let mut other = admitted.clone();
            other[changed] ^= 1;
            assert!(
                permit
                    .verify_request(&ProcessPort::default(), act, &other)
                    .is_err()
            );
        }
    }

    /// The children of a program that traps TERM are signalled after it: those it waited for soon, those its trap started
    /// when their grace is over, and one that left its group at once.
    #[test]
    fn trap_cleanup_children_are_preserved_while_preexisting_sleepers_unblock() {
        let process = |pid, inner_pid, group, ppid, handles_term| GuestProc {
            pid,
            inner_pid,
            ns_pgid: Some(group),
            ns_sid: Some(group),
            ppid,
            ns: NsId { dev: 1, ino: 2 },
            zombie: false,
            handles_term,
        };
        let trapper = process(100, 2, 2, 99, true);
        let [sleeper, cleanup] = [101, 102].map(|pid| process(pid, pid - 98, 2, 100, false));
        let escaped = process(103, 5, 5, 100, false);
        let ppids = BTreeMap::from([(100, 99), (101, 100), (102, 100), (103, 100)]);
        let long_ago = Instant::now() - CLEANUP_GRACE;
        for (child, trapper_termed, seen, after, signalled) in [
            (
                &sleeper,
                Instant::now(),
                None,
                Duration::from_millis(5),
                false,
            ),
            (&sleeper, long_ago, None, PHASE_WAIT, true),
            (&cleanup, long_ago, None, Duration::from_millis(500), false),
            (
                &cleanup,
                long_ago,
                Some(long_ago),
                Duration::from_millis(600),
                true,
            ),
            (&escaped, long_ago, None, Duration::from_millis(500), true),
        ] {
            let mut first_seen = seen.map(|at| (child.pid, at)).into_iter().collect();
            let told = should_signal_later(
                child,
                &BTreeSet::from([100, 101]),
                &BTreeSet::from([99]),
                Some(&trapper),
                &ppids,
                &BTreeSet::from([100]),
                &mut first_seen,
                &BTreeMap::from([(100, trapper_termed)]),
                after,
            );
            assert_eq!(told, signalled, "{}", child.pid);
        }
    }

    #[cfg(target_os = "linux")]
    fn shell(script: &str) -> std::process::Child {
        let mut shell = Command::new("/bin/sh");
        shell
            .args(["-c", script])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        shell.spawn().unwrap()
    }

    fn until(mut done: impl FnMut() -> bool) {
        let limit = Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(Instant::now() < limit);
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// The handle of a process that has ended and was reaped: its number may be another's now.
    #[cfg(target_os = "linux")]
    fn stale() -> TrackedHost {
        let mut ended = shell("exit 0");
        let handle = open_pidfd(ended.id()).unwrap();
        ended.wait().unwrap();
        assert!(pidfd_exited(&handle));
        TrackedHost::new(handle)
    }

    /// A number that was used again is tracked and signalled as the new process, and one that ended is tracked no longer.
    #[cfg(target_os = "linux")]
    #[test]
    fn tracked_host_pruning_and_reused_pid_replacement() {
        let mut root = shell("sleep 30 & wait; read dummy");
        until(|| !direct_children(root.id()).is_empty());
        let child = *direct_children(root.id()).iter().next().unwrap();
        let stale = stale();
        let mut termed = BTreeSet::from([stale.token]);
        let mut tracked = BTreeMap::from([(child, stale)]);
        let here = ns_of_pid(std::process::id());
        track_host_descendants(root.id(), here, &mut tracked);
        assert!(!termed.contains(&tracked[&child].token) && !pidfd_exited(&tracked[&child].fd));
        signal_tracked_host(&tracked, &mut termed, SIGTERM);
        until(|| pidfd_exited(&tracked[&child].fd));
        track_host_descendants(root.id(), here, &mut tracked);
        assert!(tracked.is_empty());
        let _ = root.kill();
        let _ = root.wait();
    }

    /// The drain reaps the very process its handle is of, and never another one under the same number.
    #[cfg(target_os = "linux")]
    #[test]
    fn drain_tracked_children_reaps_only_pidfd_bound_instance() {
        for its_own in [false, true] {
            let mut child = shell("exit 0");
            let pid = child.id();
            let handle = if its_own {
                TrackedHost::new(open_pidfd(pid).unwrap())
            } else {
                stale()
            };
            until(|| proc_status(pid).is_some_and(|status| status.zombie));
            let mut tracked = BTreeMap::from([(pid, handle)]);
            drain_tracked_children(&mut tracked);
            assert!(tracked.is_empty());
            assert_eq!(child.try_wait().is_err(), its_own);
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Tok {
        Ident(String),
        Str(String),
        Punct(char),
    }

    fn lex_raw_str(bytes: &[u8], start: usize, line: &mut usize) -> Option<(usize, String)> {
        let mut j = start;
        let mut hashes = 0usize;
        while bytes.get(j) == Some(&b'#') {
            hashes += 1;
            j += 1;
        }
        if bytes.get(j) != Some(&b'"') {
            return None;
        }
        j += 1;
        let content = j;
        while j < bytes.len() {
            if bytes[j] == b'\n' {
                *line += 1;
            }
            if bytes[j] == b'"' && (0..hashes).all(|k| bytes.get(j + 1 + k) == Some(&b'#')) {
                let text = String::from_utf8_lossy(&bytes[content..j]).into_owned();
                return Some((j + 1 + hashes, text));
            }
            j += 1;
        }
        Some((j, String::from_utf8_lossy(&bytes[content..j]).into_owned()))
    }

    fn lex_quoted_str(bytes: &[u8], mut j: usize, line: &mut usize) -> (usize, String) {
        let mut text = String::new();
        while j < bytes.len() {
            let c = bytes[j];
            if c == b'\n' {
                *line += 1;
            }
            if c == b'\\' && j + 1 < bytes.len() {
                if bytes[j + 1] == b'\n' {
                    *line += 1;
                }
                text.push(bytes[j + 1] as char);
                j += 2;
                continue;
            }
            if c == b'"' {
                return (j + 1, text);
            }
            text.push(c as char);
            j += 1;
        }
        (j, text)
    }

    fn skip_char_lit(src: &str, bytes: &[u8], start: usize) -> Option<usize> {
        if bytes.get(start + 1) == Some(&b'\\') {
            let mut j = start + 2;
            if j < bytes.len() {
                j += 1;
            }
            while j < bytes.len() && bytes[j] != b'\'' && bytes[j] != b'\n' {
                j += 1;
            }
            return (bytes.get(j) == Some(&b'\'')).then_some(j + 1);
        }
        let ch = src.get(start + 1..)?.chars().next()?;
        if ch == '\'' || ch == '\n' {
            return None;
        }
        let after = start + 1 + ch.len_utf8();
        (bytes.get(after) == Some(&b'\'')).then_some(after + 1)
    }

    fn lex_rust(src: &str) -> Vec<(usize, Tok)> {
        let bytes = src.as_bytes();
        let mut out = Vec::new();
        let mut i = 0usize;
        let mut line = 1usize;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b'\n' {
                line += 1;
                i += 1;
                continue;
            }
            if b.is_ascii_whitespace() {
                i += 1;
                continue;
            }
            if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
                let mut depth = 1usize;
                i += 2;
                while i < bytes.len() && depth > 0 {
                    if bytes[i] == b'\n' {
                        line += 1;
                        i += 1;
                    } else if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                        depth += 1;
                        i += 2;
                    } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                continue;
            }
            let raw_start = if b == b'r' {
                Some(i + 1)
            } else if (b == b'b' || b == b'c') && bytes.get(i + 1) == Some(&b'r') {
                Some(i + 2)
            } else {
                None
            };
            if let Some(start) = raw_start {
                let tok_line = line;
                if let Some((next, text)) = lex_raw_str(bytes, start, &mut line) {
                    out.push((tok_line, Tok::Str(text)));
                    i = next;
                    continue;
                }
            }
            let str_start = if b == b'"' {
                Some(i + 1)
            } else if (b == b'b' || b == b'c') && bytes.get(i + 1) == Some(&b'"') {
                Some(i + 2)
            } else {
                None
            };
            if let Some(start) = str_start {
                let tok_line = line;
                let (next, text) = lex_quoted_str(bytes, start, &mut line);
                out.push((tok_line, Tok::Str(text)));
                i = next;
                continue;
            }
            if b == b'b'
                && bytes.get(i + 1) == Some(&b'\'')
                && let Some(next) = skip_char_lit(src, bytes, i + 1)
            {
                i = next;
                continue;
            }
            if b == b'\'' {
                if let Some(next) = skip_char_lit(src, bytes, i) {
                    i = next;
                    continue;
                }
                out.push((line, Tok::Punct('\'')));
                i += 1;
                continue;
            }
            if b.is_ascii_alphabetic() || b == b'_' {
                let start = i;
                i += 1;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                out.push((line, Tok::Ident(src[start..i].to_string())));
                continue;
            }
            if b.is_ascii_digit() {
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                continue;
            }
            let ch = src[i..].chars().next().unwrap();
            out.push((line, Tok::Punct(ch)));
            i += ch.len_utf8();
        }
        out
    }

    fn paren_wraps_all(tokens: &[(usize, Tok)]) -> bool {
        if !matches!(tokens.first(), Some((_, Tok::Punct('('))))
            || !matches!(tokens.last(), Some((_, Tok::Punct(')'))))
        {
            return false;
        }
        let mut depth = 0usize;
        for (idx, (_, tok)) in tokens.iter().enumerate() {
            match tok {
                Tok::Punct('(') => depth += 1,
                Tok::Punct(')') => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 && idx + 1 != tokens.len() {
                        return false;
                    }
                }
                _ => {}
            }
        }
        depth == 0
    }

    fn cfg_pred_is_linux(tokens: &[(usize, Tok)]) -> bool {
        if matches!(
            tokens,
            [(_, Tok::Ident(k)), (_, Tok::Punct('=')), (_, Tok::Str(v))]
                if k == "target_os" && v == "linux"
        ) {
            return true;
        }
        if matches!(tokens.first(), Some((_, Tok::Ident(k))) if k == "all")
            && paren_wraps_all(&tokens[1..])
        {
            let inner = &tokens[2..tokens.len() - 1];
            let mut depth = 0usize;
            let mut start = 0usize;
            for (idx, (_, tok)) in inner.iter().enumerate() {
                match tok {
                    Tok::Punct('(') => depth += 1,
                    Tok::Punct(')') => depth = depth.saturating_sub(1),
                    Tok::Punct(',') if depth == 0 => {
                        if cfg_pred_is_linux(&inner[start..idx]) {
                            return true;
                        }
                        start = idx + 1;
                    }
                    _ => {}
                }
            }
            return start < inner.len() && cfg_pred_is_linux(&inner[start..]);
        }
        false
    }

    fn cfg_attr_is_linux(tokens: &[(usize, Tok)]) -> bool {
        matches!(tokens.first(), Some((_, Tok::Ident(k))) if k == "cfg")
            && paren_wraps_all(&tokens[1..])
            && cfg_pred_is_linux(&tokens[2..tokens.len() - 1])
    }

    fn find_matching_bracket(tokens: &[(usize, Tok)], open: usize) -> Option<usize> {
        let mut depth = 0usize;
        for (idx, (_, tok)) in tokens.iter().enumerate().skip(open) {
            match tok {
                Tok::Punct('[') => depth += 1,
                Tok::Punct(']') => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(idx);
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn scan_linux_syscalls(src: &str) -> (usize, Vec<(usize, String)>) {
        let tokens = lex_rust(src);
        let mut brace_stack: Vec<bool> = Vec::new();
        let mut pending_linux_cfg = false;
        let mut paren_depth = 0usize;
        let mut bracket_depth = 0usize;
        let mut gated = 0usize;
        let mut ungated = Vec::new();
        let mut i = 0usize;
        while i < tokens.len() {
            if matches!(tokens[i].1, Tok::Punct('#'))
                && matches!(tokens.get(i + 1), Some((_, Tok::Punct('['))))
                && let Some(close) = find_matching_bracket(&tokens, i + 1)
            {
                if cfg_attr_is_linux(&tokens[i + 2..close]) {
                    pending_linux_cfg = true;
                }
                i = close + 1;
                continue;
            }
            if matches!(tokens[i].1, Tok::Punct('#'))
                && matches!(tokens.get(i + 1), Some((_, Tok::Punct('!'))))
                && matches!(tokens.get(i + 2), Some((_, Tok::Punct('['))))
                && let Some(close) = find_matching_bracket(&tokens, i + 2)
            {
                i = close + 1;
                continue;
            }
            let in_linux = brace_stack.last().copied().unwrap_or(false) || pending_linux_cfg;
            match &tokens[i] {
                (_, Tok::Punct('(')) => paren_depth += 1,
                (_, Tok::Punct(')')) => paren_depth = paren_depth.saturating_sub(1),
                (_, Tok::Punct('[')) => bracket_depth += 1,
                (_, Tok::Punct(']')) => bracket_depth = bracket_depth.saturating_sub(1),
                (_, Tok::Punct('{')) => {
                    let enclosing = brace_stack.last().copied().unwrap_or(false);
                    brace_stack.push(enclosing || pending_linux_cfg);
                    pending_linux_cfg = false;
                }
                (_, Tok::Punct('}')) => {
                    brace_stack.pop();
                    pending_linux_cfg = false;
                }
                (_, Tok::Punct(';' | ',')) if paren_depth == 0 && bracket_depth == 0 => {
                    pending_linux_cfg = false;
                }
                (line, Tok::Ident(name)) => {
                    let forbidden = matches!(
                        name.as_str(),
                        "SYS_PIDFD_OPEN"
                            | "SYS_PIDFD_SEND_SIGNAL"
                            | "SYS_CLOSE_RANGE"
                            | "CLOSE_RANGE_CLOEXEC"
                            | "P_PIDFD"
                            | "WEXITED"
                            | "SigInfo"
                    );
                    let forbidden_call = matches!(name.as_str(), "syscall" | "waitid")
                        && matches!(tokens.get(i + 1), Some((_, Tok::Punct('('))));
                    if forbidden || forbidden_call {
                        if in_linux {
                            gated += 1;
                        } else {
                            let label = if forbidden_call {
                                format!("{name}(")
                            } else {
                                name.clone()
                            };
                            ungated.push((*line, label));
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }
        (gated, ungated)
    }

    /// Linux-only syscalls and constants stay strictly under `#[cfg(target_os = "linux")]`,
    /// signal numbers match the host OS, and non-Linux process-group stop runs without raw syscalls.
    #[test]
    fn native_stop_gates_linux_syscalls_and_uses_platform_signals() {
        #[cfg(target_os = "linux")]
        {
            assert_eq!(SIGCONT, 18);
            assert_eq!(SIGSTOP, 19);
        }
        #[cfg(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "freebsd",
            target_os = "openbsd",
            target_os = "netbsd",
            target_os = "dragonfly"
        ))]
        {
            assert_eq!(SIGCONT, 19);
            assert_eq!(SIGSTOP, 17);
        }
        assert_eq!(SIGCONT, libc::SIGCONT);
        assert_eq!(SIGSTOP, libc::SIGSTOP);
        assert_eq!(SIGTERM, libc::SIGTERM);
        assert_eq!(SIGKILL, libc::SIGKILL);
        assert_eq!(POLLIN, libc::POLLIN);
        assert_eq!(EPERM, libc::EPERM);
        assert_eq!(ESRCH, libc::ESRCH);
        assert_eq!(EINTR, libc::EINTR);
        assert_eq!(WNOHANG, libc::WNOHANG);

        let (gated, ungated) = scan_linux_syscalls(include_str!("native_stop.rs"));
        assert!(
            ungated.is_empty(),
            "ungated Linux syscall symbols in native_stop.rs: {ungated:?}"
        );
        assert!(
            gated >= 20,
            "expected structural scan to verify all gated Linux syscall sites, saw {gated}"
        );

        // Prove the structural scanner catches ungated sites and ignores comments/strings.
        assert!(
            !scan_linux_syscalls("fn f() { syscall(SYS_PIDFD_OPEN); }")
                .1
                .is_empty()
        );
        assert!(
            !scan_linux_syscalls(
                r#"#[cfg(not(target_os = "linux"))] fn f() { waitid(P_PIDFD); }"#,
            )
            .1
            .is_empty()
        );
        assert!(
            !scan_linux_syscalls(
                r#"#[cfg(any(target_os = "linux", target_os = "macos"))] const SYS_CLOSE_RANGE: i64 = 436;"#,
            )
            .1
            .is_empty()
        );
        assert!(
            !scan_linux_syscalls(
                r#"#[cfg(target_os = "linux")] const SYS_PIDFD_OPEN: i64 = 434;
fn after() { let _ = SYS_PIDFD_SEND_SIGNAL; }"#,
            )
            .1
            .is_empty()
        );
        assert!(
            scan_linux_syscalls(
                r#"// syscall(SYS_PIDFD_OPEN)
/* waitid(P_PIDFD) */
const S: &str = "SYS_CLOSE_RANGE syscall(";"#,
            )
            .1
            .is_empty()
        );

        #[cfg(not(target_os = "linux"))]
        {
            assert!(open_pidfd(std::process::id()).is_none());
            let mut cmd = Command::new("/bin/sh");
            cmd.args(["-c", "sleep 30 & wait"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0);
            close_extra_fds(&mut cmd);
            let mut child = cmd.spawn().unwrap();
            let pid = child.id();
            assert!(open_pidfd(pid).is_none());
            assert!(pgid_alive(pid));
            wait_pidfd(&None, Duration::from_millis(1));
            let mut tracked = BTreeMap::new();
            drain_tracked_children(&mut tracked);
            assert!(tracked.is_empty());
            signal_group(pid, SIGTERM);
            until(|| matches!(child.try_wait(), Ok(Some(_))));
            until(|| !pgid_alive(pid));
        }
    }

    /// Fenced `native_stop` runs omit `--host-fd` on Linux (where `NATIVE_WATCH` gives the guest
    /// tree its two-second `SIGTERM` grace on controller death) and keep `--host-fd 0` off Linux.
    #[test]
    fn fenced_build_command_uses_host_fd_only_off_linux() {
        let dir = tempfile::tempdir().unwrap();
        let act = Id::of(Purpose::new("test.native_stop.build_command"), &[b"act"]);
        let asked = Asked {
            worktree: dir.path().display().to_string(),
            command: "true".into(),
            env: Vec::new(),
            keep: 4,
            tree: false,
            owners: false,
            fenced: true,
            admit: String::new(),
            actor: String::new(),
        };
        let mut files = RunFiles::prepare(act);
        let (command, host_death_wr) = build_command(
            &ProcessPort::default(),
            Some(Path::new("/bin/host-node")),
            dir.path(),
            &asked,
            &mut files,
        )
        .expect("fenced build_command");
        let args: Vec<&OsStr> = command.get_args().collect();
        #[cfg(target_os = "linux")]
        {
            assert!(
                !args.contains(&OsStr::new("--host-fd")),
                "Linux native_stop must not pass --host-fd to sandbox-run: {args:?}"
            );
            assert!(
                host_death_wr.is_none(),
                "Linux native_stop must not hold a host_death_wr pipe"
            );
        }
        #[cfg(not(target_os = "linux"))]
        {
            assert!(
                args.windows(2)
                    .any(|pair| pair == [OsStr::new("--host-fd"), OsStr::new("0")]),
                "non-Linux native_stop must keep --host-fd 0: {args:?}"
            );
            assert!(
                host_death_wr.is_some(),
                "non-Linux native_stop must keep host_death_wr"
            );
        }
    }
}
