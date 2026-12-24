# host-job-unit: the job dies at its own bound

A narrow Linux host library (`host_job_unit`) and its opt-in qualification program
(`host-job-unit-qualify`). One job is one host-owned unit: the host's service manager, not an engine
process, bounds the whole tree of the job, cuts it off at its own bound and records its end. The
library names no engine process; ordinary program execution (`PinnedBuild`, `ChildBudget`,
`Supervisor` of the base host) is unchanged.

## The contract

`JobControl::open(journal)` takes the caller's protected journal directory (a missing one is made
with no access for group or others; a link or a file is no journal).
`plan` binds a request to its unit `oneiron-job-<66 hex of the key>`, `start = now`,
`deadline = now + maximum_ms`, `term = deadline - grace_ms`, no network and a file wall; it reads the
mirror to check the pins and changes nothing. `launch` plans again, claims the key durably
(`Exists` on reuse), then has the backend `isolate`, `arm` and `exec`, in that order, with the same
plan; the first error stops it and the claim stays. `launch_when` does the same and asks its caller
twice whether the unit may start: with the key claimed and nothing made, and with the unit armed,
right before `exec`. A refusal is recorded with its word (`<key>.barred`), the unit is taken back
(`disarm`) and the key gets its one end, `barred` at no length; `exec` is not called. A step the
host failed and said why of (`Error::Failed`, below) ends the key the same way: its words are
recorded (`<key>.failed`, read back by `failed`), the unit is taken back and the key gets its one
end, `failed` at no length. Any other error of a step says nothing of the unit and leaves the key
without an end. A unit that cannot be shown gone keeps its claim and no end, and `collect` takes it
back later.
`collect` asks the host (`observe`) until an
end is final and keeps that one end (`Late` when the unit was empty only after its deadline; the end
is kept); `end` reads the kept end and asks nobody. `stop` has the backend tell the whole unit to end
(it is killed once the grace has passed), `kill` has it kill the whole unit at once, also while it is
stopping. Neither records an end: only a unit seen empty is one. A backend that cannot kill says so.

The evidence protocol, the same for `Linux` and for any controlled backend: `arm(plan, recorder)`
establishes a cutoff and a host recorder; `observe` answers `Empty` only for a whole unit the host
saw empty, with the host's release evidence id. `collect` accepts it only with the plan's key, unit
and start, an interval that does not run backwards and a release id that is not the job's own key
and, once the host recorder wrote `<recorder>/<unit>.release` (the `Linux` recorder does, when the
whole unit is empty), the id on that file's first line (66 lowercase hex characters).

## The production backend `Linux`

systemd's system instance holds everything, driven by `systemd-run`, `systemctl` and `busctl`:

- `isolate`: the account exists, is not root and is not the caller; the scratch is a directory of
  that account with no access for others, on a filesystem no larger than `disk_bytes` (a directory
  its caller made for the job, and so owns, is given to the account first, which only root can do);
  for a unit that names a card, best-effort creation of `<scratch>/cuda-cache` (mode 0700, owned by
  that account) before the unit starts; then the transient slice `<unit>.slice` with `MemoryMax`, `MemorySwapMax=0`, `TasksMax` and
  `DevicePolicy=closed` (with a `DeviceAllow` for each node of a named device).
- `arm`: writes `<unit>.record.sh` and `<unit>.cutoff.sh` into the journal; defines the service
  `<unit>.service` in that slice, held behind the path unit `<unit>.path` (it waits for
  `<journal>/<unit>.exec`, which nobody writes): `--uid=<account>`, `ExitType=cgroup`,
  `KillMode=control-group`, TERM then KILL after `TimeoutStopSec` = the grace less three margins
  (margin = min(grace/8, 50 ms)), no network (`PrivateNetwork`, `IPAddressDeny=any`, and
  `RestrictAddressFamilies=` with nothing after it for a unit with no card, or
  `RestrictAddressFamilies=AF_UNIX` paired with empty private mounts on `/run`, `/var/run` and
  `/dev/shm` plus closed `/dev/log` and `/var/spool` when a card is named; below), a read-only
  system, `ProtectHome=tmpfs`, the mirror hidden but
  for the entry and the inputs (read-only), the scratch the one writable place, the journal
  inaccessible, `LimitFSIZE=<disk_bytes>`, `PrivateDevices` for CPU only or the nodes of the named
  device alone (below), `Environment=CUDA_CACHE_PATH=<scratch>/cuda-cache` when a card is named and
  that host-made private folder stands inside the scratch (below), and the recorder as its privileged
  `ExecStopPost`; then the timer
  `<unit>-cutoff.timer`, due one margin before `term`, whose service notes the moment in
  `<journal>/<unit>.cutoff` and stops the service. A step that fails takes back what the steps
  before it made (`disarm`) and says why.
- `exec`: `systemctl start <unit>.service`. A start that fails of a service the manager then shows
  `inactive` or `failed` never ran the entry: `Error::Failed` with what `systemctl` said. When the
  manager cannot say (no answer, another state), `Error::Unknown`, and `observe` decides.
- `stop`: `systemctl stop --no-block <unit>.service`. `kill`: `systemctl kill --signal=SIGKILL
  <unit>.service`, which reaches every process of the unit.
- `observe`: `systemctl show` and `busctl get-property` of the service and of its cutoff, and the
  kernel's `cgroup.events` of the slice: `Empty` only when the service is inactive and the slice
  holds no process.
- `disarm`: `systemctl stop` of the path unit, the cutoff timer, the service and the slice, one call
  each, then a look at each: `Ok` only when all four are inactive. One call for all four would stop
  none of them when one was never made: systemd 262 refuses such a call whole ("Unit … not loaded.",
  exit 5).

### What a failed step says

Every command of the backend that fails (`busctl`, `systemd-run`, `systemctl`, and `getent` and
`stat` of `isolate`) gives back `Failed`: its command line, its exit status (`None` when it had none:
it could not be started, or a signal ended it) and its standard error. The command line is every word
up to `--` and the program after it; the words of the job's own program behind it are counted, never
shown, so no argument of the job is told. Each of the two texts is cut to its first `SAID_BYTES` (2048)
bytes, back to a whole character, and then says how many bytes more there were. A step of the
backend's own (a script it writes into the journal, the cutoff that is already due) is named in place
of a command, with its error in place of the standard error. The words go to the engine's stderr as
one line as well. `isolate`, `arm`, `exec`, `stop` and `kill` answer `Error::Failed` with them (a
failed `getent` is `Account`, a failed `stat` `Isolation`, as before); `observe` keeps
`Error::Unknown` for anything it cannot read.

### `RestrictAddressFamilies` on systemd 262

`RestrictAddressFamilies=none` is a word of a unit file. `systemd-run` 262 sends it to the manager as
it is, as an allow list that names one family, `none`; the manager refuses it, and with it the whole
transient unit: "Failed to start transient path unit: Failed to set unit properties: Invalid argument".
That is what the first card proof met: the slices were made, then no path, service or timer unit.
`RestrictAddressFamilies=` with nothing after it reaches the manager as an empty allow list, and
the service it starts is refused every family (`AF_UNIX`, `AF_INET`, `AF_INET6`, `AF_NETLINK` and
`AF_PACKET` were tried: "Address family not supported by protocol"). The manager writes that list
into the transient unit as `RestrictAddressFamilies=none`, and a service started after a
`systemctl daemon-reload` is refused every family all the same.

In the second card proof (24 Dec 22:26, on an RTX 4090 under systemd 262), both units armed and
ran, the unit that named the card saw it alone and the unit that named none saw none, and cleanup
left nothing standing — but the command in the card's unit ended with exit 1: `libcuda.so.1`
answered `CUDA_ERROR_OPERATING_SYSTEM (304)` from `cuInit`, because the empty allow list blocks
`AF_UNIX` as well. Probes carrying the backend's walls on the same card showed that
`RestrictAddressFamilies=AF_UNIX` passes every CUDA step (while `AF_NETLINK` alone fails), with
`LimitFSIZE`, `DevicePolicy=closed` and the card's three `DeviceAllow` nodes still on.

A unit that names no card keeps `RestrictAddressFamilies=` (the empty allow list, no family at all)
and is unchanged byte for byte in its properties. A unit that names a card gets
`RestrictAddressFamilies=AF_UNIX` and no other family. `PrivateNetwork=yes` and `IPAddressDeny=any`
still close IP and isolate the host's abstract sockets.

The third card proof (25 Dec 03:47, RTX 4090, systemd 262) passed every CUDA step with both
`/run/nvidia-persistenced` and `/run/ssh-unix-local` closed, and showed that a deny list of names
cannot close sockets added by a host, package or systemd release (such as
`/run/ssh-unix-local/socket`). A card unit therefore hides host socket trees by construction (an
allow-list mount view, `CardSocketView` in `hosts/job-unit/src/linux.rs`):

- `TemporaryFileSystem=/run:ro` and `TemporaryFileSystem=/var/run:ro` replace `/run` (and `/var/run`
  where it is not a symlink to `/run`) with empty, read-only private `tmpfs` mounts. Nothing under
  `/run` is given back (`CARD_DRIVER_RUN_PATHS` is empty) unless a future card proof shows the
  driver needs a specific path by name.
- `TemporaryFileSystem=/dev/shm:mode=1777,nosuid,nodev` gives the card unit an empty private
  `/dev/shm`, since `PrivateIPC=yes` does not isolate POSIX shared memory and card units do not set
  `PrivateDevices=yes`.
- `PrivateTmp=yes`, `ProtectHome=tmpfs`, `InaccessiblePaths=-/root -/srv -/opt -/mnt -/media -/var/lib`
  and `InaccessiblePaths=-/dev/log -/var/spool` keep `/tmp`, `/var/tmp`, `/home`, `/root`,
  `/run/user`, `/var/lib`, `/var/spool` and `/dev/log` out of the unit's host view without relying
  on `HOST_SOCKET_PATHS`.
- None of the `TemporaryFileSystem=` properties uses an ignore-missing prefix, and there is no
  fallback: if the service manager refuses any of them, `systemd-run` fails, `arm` disarms the
  slice, and the card unit never starts.
- `HOST_SOCKET_PATHS` stays only as a secondary defense-in-depth `InaccessiblePaths=-...` wall; no
  security guarantee or new test relies on it.

### The compiled-kernel cache of a card unit

A card unit runs as an unprivileged account with `ProtectHome=tmpfs` and `ProtectSystem=strict`, so
without `CUDA_CACHE_PATH` the CUDA driver recompiles PTX kernels on every run. To keep compiled
kernels without sharing state across orders, units or seats or adding any writable path outside the
unit's own scratch (`KernelCache` in `hosts/job-unit/src/linux.rs`):

- For a unit that names a card, `isolate` creates `<scratch>/cuda-cache` (mode `0700`, owned by the
  unit's account) inside the unit's own scratch — before `given_to` hands a caller-made scratch to
  the unit's account. Because `BindPaths=<scratch>` already binds the scratch read-write, no second
  writable mount is added.
- `arm` emits `Environment=CUDA_CACHE_PATH=<scratch>/cuda-cache` only when `KernelCache::verified`
  confirms that the unit names a card, `scratch` is an absolute plain safe directory owned by the
  unit's account (no other-access bits, no declared output colliding with `cuda-cache`), and
  `<scratch>/cuda-cache` is a real directory (never a symlink) on the same filesystem, canonicalizing
  strictly to `<scratch>/cuda-cache`, owned by the unit's account with exact mode `0700`.
- No cache is shared between orders, units or seats: each unit has its own scratch and therefore its
  own `<scratch>/cuda-cache`.
- A unit that names no card neither gets `<scratch>/cuda-cache` created nor receives
  `CUDA_CACHE_PATH`.
- When the folder cannot be made or fails verification (missing, foreign owner, wrong mode, symlink,
  non-directory, different filesystem), the unit still starts with no `CUDA_CACHE_PATH` (it compiles
  again) and never receives a path outside its scratch. Every card socket wall stays unchanged.

## The device of a job

A job names no device or one. With none its unit has `PrivateDevices=yes`: a `/dev` of its own, where
no card stands. With one it has `DevicePolicy=closed` and a `DeviceAllow=<node> rw` for each node that
device needs, in the slice, which bounds the whole tree, and in the service. The unit cannot open any
other device. It may still see its name below `/dev`.

One of NVIDIA's cards is named by its own node, `nvidia<minor number>`. It needs three:

| Node | Whose it is | Why the unit needs it |
|---|---|---|
| `/dev/nvidia<minor number>` | this card's alone | the card itself: its memory and its work go through it |
| `/dev/nvidiactl` | the driver's, one for all cards | a program opens it first, to ask the driver which cards there are and to take one |
| `/dev/nvidia-uvm` | the driver's, one for all cards | the driver's memory manager, without which CUDA does not start |

Any other device is its one node and nothing beside it.

What this list holds, and what it does not:

- A unit on card A cannot open card B's own node: it is not in the list.
- The two control nodes are shared by every card, so a unit on card A talks to the driver that also
  runs card B. What the driver tells there of card B, and what it lets a program do to a card whose
  own node the program does not hold open, is the driver's rule. The service manager has no say in it,
  and this list does not hold it.
- The nodes must be there when the unit starts: the manager reads their numbers then, and passes over
  a path that is not there. Where the driver has not made `/dev/nvidia-uvm` yet, the unit starts and
  cannot use its card.
- Left out, as no job here needs them: `/dev/nvidia-uvm-tools` (profilers), `/dev/nvidia-modeset`
  (displays) and `/dev/nvidia-caps/`. Without the last a card that is cut into parts (MIG) cannot be used.

Which nodes a card needs was written from what is known of the driver. No unit has run on a card with
this list yet: `hosts/home/tests/train_order_on_a_card.sh` looks at one on a machine that has a card,
and that run is owed.

## Qualification on an authorised disposable Linux host

Never in the build box, never on a host that runs services someone needs.

Prerequisites: a disposable Linux host with systemd 254 or newer as PID 1 and the unified cgroup
hierarchy; `systemd-run`, `systemctl`, `busctl`, `getent`, GNU coreutils (`stat`, `sleep`, `date`,
`sync`) and `/bin/sh`; the right to manage system units for the user that runs the program
(granted by the host's policy beforehand; the program never elevates); a separate job account
(not root, not the caller); a fresh scratch directory owned by that account, mode 0700 or 0770, on
a filesystem no larger than `--disk-bytes` (for example its own small tmpfs); a journal directory
of the caller, mode 0700; a mirror directory that holds the fixture entry, executable, readable by
the job account. Keep the journal, the mirror and the scratch below `/home` and out of `/tmp`,
`/var/tmp`, `/root`, `/srv`, `/opt`, `/mnt`, `/media` and `/var/lib`, which the unit hides or makes
private; below `/home` the unit sees only the paths bound for it, with names of letters, digits,
`/`, `.`, `_` and `-` alone. The fixture entry (no arguments, no inputs) leaves a descendant that
ignores TERM:

```sh
#!/bin/sh
sh -c 'trap "" TERM; while :; do sleep 1; done' &
```

Invocation (every flag once, nothing else; the pin is the lowercase BLAKE3 hex of the entry's bytes,
as `ContentHash::of` computes it, for example with `b3sum`):

```text
host-job-unit-qualify qualify --disposable --journal DIR --mirror DIR --entry REL --pin HEX64 --scratch DIR --account NAME --maximum-ms N --grace-ms N --memory-bytes N --tasks N --disk-bytes N
```

What it does: a fresh key; two throwaway engine processes of its own (`sleep`); the launch through
`Linux`; it stops those two engines and nothing else, keeps no timer on the job, reopens the
journal, collects the end from the host, reopens once more and counts the ends.

Evidence: on exit 0, stdout is one JSON object and a line feed with exactly the keys `key`,
`release`, `unit`, `start_ms`, `term_ms`, `deadline_ms`, `empty_ms`, `ends_after_reopen`, `cause`
(`"cutoff"`), `both_engines_gone` and `tree_empty`. Exit 0 only when the cause is the cutoff, the
cutoff fired between start and term, the unit was empty between term and deadline, both engines
were gone, the slice held no process and the reopened journal held exactly one end. Exit 1: an
observed mismatch; exit 2: usage, the missing opt-in, prerequisites, tooling or an incomplete
observation; both with an empty stdout and the reason on stderr. The journal keeps the claim, the
end, the recorder's `<unit>.release` and the cutoff's `<unit>.cutoff`.

Cleanup (the run's own units and folders only):

```sh
for unit in oneiron-job-<hex>-cutoff.timer oneiron-job-<hex>.path oneiron-job-<hex>.service oneiron-job-<hex>.slice; do
  systemctl stop "$unit"
done
systemctl reset-failed oneiron-job-<hex>.service oneiron-job-<hex>-cutoff.service
rm -rf <journal> <scratch>
```

One `systemctl stop` for each unit: a call that names a unit that is not there stops none of the
others.

## Two observations, kept apart

- The local CPU contract: `tests/seat_unit_dies_at_its_own_bound.rs` (`pinned_launch_plan`,
  `enforce_before_exec`, `whole_tree_deadline`, `durable_single_end`) runs the production
  `JobControl` with a controlled backend and a pinned CPU input, offline, with no account, service
  or device of the host. `tests/barred_before_exec.rs` does the same for a refused start. The tests
  of `src/linux.rs` run `Linux` against stand-ins of `systemd-run`, `systemctl` and `busctl` on the
  path: a failed `systemd-run` gives back its words, and an `arm` that failed after `isolate` stops
  the slice `isolate` made, by a stand-in `systemctl` that refuses a stop as systemd 262 does.
- systemd 262.1 as PID 1 in a container of user, mount, cgroup, network and PID namespaces, with no
  root of the host (24 Dec 2026, for the fix of the first card proof): the `systemd-run` arguments of
  `held_service` and `cutoff_timer`, one property at a time and all together, against that manager:
  only `RestrictAddressFamilies=none` is refused (above). With `RestrictAddressFamilies=` the held
  service armed whole and its `systemctl start` ran the entry inside the walls: its working
  directory the scratch, `/home` showing the bound folder alone, the mirror showing the entry and the
  input alone, `AF_UNIX` refused, the recorder run after it, exit 0. A `systemctl stop`
  that names a unit never made fails whole and stops nothing (exit 5); one call for each unit stops
  the others; empty `oneiron-job.slice` and `oneiron.slice` stop. What that run could not show: it
  ran as the root of its own user namespace, with no account but root mapped (no `--uid` of another
  account), no device control of the host's cgroup, no card and no node of a driver. The
  `disarm` and the `kill` of `Linux` have still not run against the host's own service manager.
- The disposable Linux run of `host-job-unit-qualify`: NOT RUN in this cut, and owed. No result of
  the local contract stands in for it.
