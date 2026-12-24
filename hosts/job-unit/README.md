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
(`disarm`) and the key gets its one end, `barred` at no length; `exec` is not called. A unit that
cannot be shown gone keeps its claim and no end, and `collect` takes it back later.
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
  then the transient slice `<unit>.slice` with `MemoryMax`, `MemorySwapMax=0`, `TasksMax` and
  `DevicePolicy=closed` (with a `DeviceAllow` for each node of a named device).
- `arm`: writes `<unit>.record.sh` and `<unit>.cutoff.sh` into the journal; defines the service
  `<unit>.service` in that slice, held behind the path unit `<unit>.path` (it waits for
  `<journal>/<unit>.exec`, which nobody writes): `--uid=<account>`, `ExitType=cgroup`,
  `KillMode=control-group`, TERM then KILL after `TimeoutStopSec` = the grace less three margins
  (margin = min(grace/8, 50 ms)), no network (`PrivateNetwork`, `IPAddressDeny=any`,
  `RestrictAddressFamilies=none`), a read-only system, `ProtectHome=tmpfs`, the mirror hidden but
  for the entry and the inputs (read-only), the scratch the one writable place, the journal
  inaccessible, `LimitFSIZE=<disk_bytes>`, `PrivateDevices` for CPU only or the nodes of the named
  device alone (below), and the recorder as its privileged `ExecStopPost`; then the timer
  `<unit>-cutoff.timer`, due one margin before `term`, whose service notes the moment in
  `<journal>/<unit>.cutoff` and stops the service.
- `exec`: `systemctl start <unit>.service`.
- `stop`: `systemctl stop --no-block <unit>.service`. `kill`: `systemctl kill --signal=SIGKILL
  <unit>.service`, which reaches every process of the unit.
- `observe`: `systemctl show` and `busctl get-property` of the service and of its cutoff, and the
  kernel's `cgroup.events` of the slice: `Empty` only when the service is inactive and the slice
  holds no process.
- `disarm`: `systemctl stop` of the path unit, the cutoff timer, the service and the slice, then a
  look at each: `Ok` only when all four are inactive.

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
systemctl stop oneiron-job-<hex>-cutoff.timer oneiron-job-<hex>.path oneiron-job-<hex>.slice
systemctl reset-failed oneiron-job-<hex>.service oneiron-job-<hex>-cutoff.service
rm -rf <journal> <scratch>
```

## Two observations, kept apart

- The local CPU contract: `tests/seat_unit_dies_at_its_own_bound.rs` (`pinned_launch_plan`,
  `enforce_before_exec`, `whole_tree_deadline`, `durable_single_end`) runs the production
  `JobControl` with a controlled backend and a pinned CPU input, offline, with no account, service
  or device of the host. `tests/barred_before_exec.rs` does the same for a refused start. The
  `disarm` and the `kill` of `Linux` have not run against a service manager.
- The disposable Linux run of `host-job-unit-qualify`: NOT RUN in this cut, and owed. No result of
  the local contract stands in for it.
