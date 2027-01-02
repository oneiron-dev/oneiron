# tools/price_proof: price, money lines and policy decisions for every input

Five arithmetic functions and fifteen policy decisions. This folder holds a proof of each, checked by the kernel of Lean 4, for every
input it can be given. None of them panics, and each always ends. `<name>/Spec.lean` is the statement, one page: read it and
nothing else to know what is claimed.

| Name | Function | It answers |
|---|---|---|
| `price` | `checked_ceiling`, core/core-gate-read/src/quote.rs | `ZeroInput` if an input is 0, `Overflow` if the exact price does not fit 64 bits, else the exact price: the duration in whole quanta, rounded up, times the rate, in whole Line units, rounded up |
| `room` | `checked_room`, the same file | what the cap leaves after what is settled and held, 0 when they pass it; `Overflow` if the two do not fit 64 bits |
| `fits` | `fits_room`, the same file | whether settled, held and the price together stay within the cap; `Overflow` if they do not fit 64 bits |
| `take` | `LineCount::with_hold`, core/core-line/src/hold.rs | a new hold: `OverCap` if held plus spent plus the amount pass the cap, else the count with the amount in held. So **a hold never takes held plus spent past the cap** |
| `close` | `LineCount::closed`, the same file | the end of a hold: the amount leaves held, and spent grows by the cost, never by more than the amount; by the whole amount when the cost is not known. So **it never raises held plus spent** |
| `rank` | `pass_rank`, core/core-grant/src/rows.rs | the comparison key for pass rewrites: None < Live < Bound < any terminal state, with Spent, TakenBack and Ended tied |
| `summary` | `summary_state`, core/core-line/src/rows.rs | NoHold, Held and HeldOutcomeUnknown report Held; Spent alone reports Spent; GivenBack and WrittenOff report GivenBack |
| `direction` | `direction_from`, core/core-setting/src/compare.rs | both no-wider tests true means Same, only the forward one means Tightens, only the reverse one Loosens, neither CannotCompare |
| `loose` | `Direction::is_loose`, the same file | only Tightens and Same are safe: Loosens, CannotCompare and Changed are loose |
| `band` | `is_valid_band`, core/core-memory/src/word_band.rs | the stored sensitivity byte is valid exactly at 0, 1, 2, 3 and 255 (sealed); the whole gap is rejected |
| `waiting` | `AskState::is_waiting`, core/core-checkin/src/ask.rs | exactly Open, Held and HeldByObjection still wait |
| `closed` | `AskState::is_closed`, core/core-checkin/src/ask.rs | exactly LetGo, Withdrawn and Replaced are closed without a go; not the complement of waiting |
| `go` | `Reply::is_go`, core/core-checkin/src/ask.rs | ApproveOnce, StopAsking and ApproveAlways count as a go; Deny does not |
| `risky` | `RiskCause::is_risky`, core/core-checkin/src/ask.rs | RiskyPower, ProgramOwnProof and OwnerCommits carry the risk mark, ordinary MissingPower does not |
| `erase` | `PresenceState::is_erase`, core/core-memory/src/life.rs | all five erase stages from EraseBegun to ErasedClosedWithRemovedMachine and no other state; neither Deleted nor Sealed counts |
| `lower` | `CountsFor::lower`, core/core-setting/src/slot.rs | the more restrictive of both counts, from Full through SafeMove and Held to Proposal; either Proposal vetoes |
| `identify` | `CircleAccess::may_identify`, core/core-setting/src/read.rs | both visibility and inspection are required to identify the source |
| `disclosure` | `DisclosureProfile::is_no_wider_than`, core/core-scope/src/disclosure.rs | the exact order MeetAllReaders ≤ OwnerPresentTierB, including equality and rejecting the reverse widening |
| `standing` | `standing`, core/core-gate-read/src/crypto_policy.rs | every slot standing survives the policy read conversion, including Conflict and Unreadable as distinct from Settled and Empty |
| `peer` | `<BehindState as From<StoredBehind>>::from`, core/core-replica/src/behind.rs | decoding a stored replica state preserves NotFilled, Behind, CaughtUp and BehindErase distinctly |

## The one command

    python3 -I tools/price_proof/check.py

| Exit | Word | Meaning |
|---|---|---|
| 0 | PROVED | all requested statements hold for the code as it stands |
| 3 | STEPS MOVED | they hold, but a function compiles to other steps than the ones written down (a new name for a part, a line moved). Run it with `--write-steps` and hand in the changed `Steps.lean` |
| 1 | NOT PROVED | no proof fits this code. Read it as a changed price or a changed count until someone shows that it is not |
| 2 | NOT CHECKED | the check could not run. It is not a pass |

`--faults` is the control: it plants 42 faults, each in a copy of its own, and Lean must refuse every one. A fault that was not run, or
that failed for another reason, counts as bad.

It needs x86-64 Linux with glibc, `bwrap` (bubblewrap, with user namespaces), `git`, `curl`, `zstd`, `tar`, a C compiler for linking and
Python 3.11; no Rust and no Lean, it brings its own. The first run fetches 0.9 GB, builds the verifier and compiles Anneal's own theory. For the original arithmetic checks only, measured on a machine
of 16 threads that other work kept busy: 5 minutes to set up, 5 to 9 for the five proofs, 11 to 16 for their eleven faults. The work folder keeps 3.9 GB. Three proofs
run side by side and take 6 GB of memory at the peak; `--jobs 1` runs them one after another.

## How it works

`check.py` copies the functions and type declarations verbatim into a standalone crate. No rewritten match tables or Rust models.
For fieldless enums, `VARIANTS` checks outer derives, variant names, shape and order before copying: a reorder could change
the meaning of a tag. The standalone crate has no serde. It omits the outer derives, retaining only `Default` for the verbatim
`#[default]` on MeetAllReaders and `Clone, Copy` for the two casts in `lower`. `identify` also pins the order of the two bool
fields. `identify` and `disclosure` copy just the relevant method inside its original impl header; sibling methods require
workspace types. The `slot_rows` macro in slot.rs is checked verbatim before excluding it from the shadowing scan.

`standing` checks the imports of SlotStanding and PolicyStanding and the latter's re-export by core-secret. `peer` checks the
BehindState import and copies the complete `From<StoredBehind>` impl. The pass rows import `crate::types::*`: that module
is also scanned for shadowing. `band` copies the entire `level` module from core/core-rows/src/scope.rs, not a second list of constants.

[Anneal](https://github.com/google/anneal) (Google, alpha) takes the compiler's own intermediate code (MIR) of that copy into Lean and has the
kernel check the proof against it. Anneal is a stranger's program: it runs in a box (`box.sh`) that sees no home, no key and, once
it is set up, no network.

| File | What it holds | Who writes it |
|---|---|---|
| `<name>/Spec.lean` | the statement | a person; it changes only when the answer is meant to change |
| `<name>/Steps.lean` | steps through the compiled function | arithmetic: `write_steps.py` from capture; small matches: by hand |
| `<name>/Proof.lean` | why the steps cover every input | a person |
| `Lemmas.lean`, `Calls.lean`, `Memory.lean`, `price/Rounding.lean` | the arithmetic, the calls into other functions and the memory they share | a person |
| `Scalar.lean`, `Decisions.lean` | entry and termination for the matches in Anneal profiles v1 and v2 respectively | a person |
| `paths` | the files an edit of which is judged anew | a person; `check.py` refuses to copy from a file that is not in it |

`write_steps.py` is not trusted: Lean checks every line it writes, and it cannot touch a statement. `--write-steps` applies only to
the original five. For the decisions, Lean reduces the small matches directly against the captured body. `rank`, `loose`,
`band`, `waiting`, `closed`, `go`, `risky`, `erase` and `lower` use the scalar profile (empty caller memory). `direction`,
`summary`, `identify`, `disclosure`, `standing` and `peer` use v2 (all valid caller memories). The byte proof handles the
entire reserved interval symbolically. The finite step counts are proof witnesses, not execution limits on callers.
There is no automatic regeneration for the decisions: if a change breaks a walk, inspect `Steps.lean` and its spec.

## The fork

The verifier is not Anneal as published but a fork of it: `fork/` holds five patches, and `pins.sh` names the commit of Anneal they stand on and
the commit they make. `setup.sh` builds the fork from the two and stops when it comes out as another commit. Each receipt of
Anneal names the program that captured the code by its hash; `verifier.json`, kept beside the receipts, ties that hash to both commits.

Why a fork: Anneal refuses `ok_or`, `map_err`, `and_then` with a closure, and calls of a function by its name. The fork reads the bodies of
those core functions out of the compiler's own library, as Anneal itself does for iterators over slices. The code here is written as one would write
it, and the tool was made to take it.

**What the fork adds to what must be trusted.** The capture is the part that says what the Rust *means*, and the kernel does not check it. The
patches change the capture (about 290 lines) and nothing in Lean. The last patch adds `FORK.md`, which lists each change and what is trusted because of
it. The planted faults are the guard: the job runs them whenever the verifier changes.

To move to a newer Anneal: put the patches on it (`git am --keep-non-patch --committer-date-is-author-date`), write new ones (`git format-patch -N
--zero-commit --no-signature`), change both commits in `pins.sh`, and run `check.py`, then `check.py --faults`. A patch whose work Anneal has taken over is dropped.
Anneal is used under the Apache License, Version 2.0, and the patches are under the same licence.

## The job

`job.sh run` stands apart from a row's checks and never holds a row back. When a file named in `paths` has changed on the branch, it judges
the newest commit and tells the lead what is not PROVED, then again every day until a commit is PROVED. When the verifier has changed (a patch, a pin, the check),
it runs the planted faults first. `job.sh status` is red when the present code was never judged, so a job that stopped running shows. There is no switch to
silence it. As a timer of the user's own systemd (`~/.config/systemd/user/`), then `systemctl --user enable --now price-proof.timer`:

    # price-proof.service
    [Service]
    Type=oneshot
    ExecStart=<clone>/tools/price_proof/job.sh run <clone> rebuild <state folder> <the command that tells the lead>

    # price-proof.timer
    [Timer]
    OnCalendar=*:0/10
    Persistent=true
    [Install]
    WantedBy=timers.target

The telling command gets the message as its last argument. The state folder holds the verifier, the last judgement and its evidence (`last/`).

## What it does not say

- It is about the MIR of the nightly compiler Anneal pins, at optimisation level 0, and about the optimised library code of that compiler; not about
  this workspace's compiler and not about the shipped binary.
- Anneal's model of Rust is alpha and has had no independent audit; its receipts name the assumptions. `fits` and `take` hold a closure that borrows
  a number, so the assumptions on memory are used there. The model has no rule on aliasing.
- It says what the twenty functions answer. It does not verify their callers. In particular, `rank` does not establish atomicity or
  prove the rewrite itself. `summary` does not settle a hold. `direction` assumes the two order answers as inputs; neither it nor
  `loose` proves the comparator, electorate, quorum or grant check. `band` checks a byte, not an entire parser or its provenance.
- The ask predicates do not prove who can answer, that a permission is spent once, or how a quorum is tallied. `lower`
  combines two counts already assigned. `identify` takes two admission bits as given. `disclosure` orders two profiles;
  it does not evaluate readers. `standing` translates the status, not the policy. `peer` decodes replica lag; neither it
  nor `erase` proves reconciliation or physical deletion.
- `take` and `close` are the arithmetic of one hold. A cap that is lowered later, a charge recorded by hand and a hold that is imported may leave a line over its
  cap, and are meant to. That two holds of one moment do not both land is the store's promise (it expects the version it has read), and is not proved here.
