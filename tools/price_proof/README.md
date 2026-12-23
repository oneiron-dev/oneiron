# tools/price_proof: the price the Gate computes is proved for every input

`checked_ceiling` (core/core-gate-read/src/quote.rs) is the price the Gate's check-in computes again before it takes a quote.
This folder holds a proof, checked by the kernel of Lean 4, that for all 2^256 inputs it answers:

- `ZeroInput` if the duration, the quantum, the rate or the divisor is 0;
- `Overflow` if the exact price does not fit 64 bits;
- else the exact price: the duration in whole quanta, rounded up, times the rate, in whole Line units, rounded up.

It never panics and always ends. `price/Spec.lean` is this statement, one page: read it and nothing else to know what is claimed.
`room/` and `fits/` hold the same for `checked_room` and `fits_room`.

## The one command

    python3 -I tools/price_proof/check.py

| Exit | Word | Meaning |
|---|---|---|
| 0 | PROVED | the three statements hold for quote.rs as it stands |
| 3 | STEPS MOVED | they hold, but the function compiles to other steps than the ones written down (a new name for a part, a line moved). Run it with `--write-steps` and hand in the changed `Steps.lean` |
| 1 | NOT PROVED | no proof fits this code. Read it as a changed price until someone shows that it is not |
| 2 | NOT CHECKED | the check could not run. It is not a pass |

`--faults` is the control: it plants five faults, each in a copy of its own, and every one must be refused.

It needs x86-64 Linux with glibc, `bwrap` (bubblewrap, with user namespaces), `git`, `curl`, `zstd`, `tar`, a C compiler for linking and
Python 3.11; no Rust and no Lean, it brings its own. The first run fetches 0.9 GB and builds the verifier. Measured on a machine of 16
threads that other work kept busy: 12 minutes for the first run (4 of them to set up), 2 to 4 minutes after that. The work folder keeps 3.9 GB. The three proofs run side by side and take 6 GB of memory at the peak; `--jobs 1`
runs them one after another.

## How it works

`check.py` copies the three functions and their error byte for byte out of quote.rs into a crate that holds nothing else.
[Anneal](https://github.com/google/anneal) (Google, alpha, pinned in `pins.sh`) takes the compiler's own intermediate code (MIR) of
that copy into Lean and has the kernel check the proof against it. Anneal is a stranger's program: it runs in a box (`box.sh`) that
sees no home, no key and, once it is set up, no network.

| File | What it holds | Who writes it |
|---|---|---|
| `<name>/Spec.lean` | the statement | a person; it changes only when the price is meant to change |
| `<name>/Steps.lean` | one line for each statement the compiler made | `write_steps.py`, from Anneal's capture |
| `<name>/Proof.lean` | why the steps cover every input | a person |
| `Lemmas.lean`, `price/Rounding.lean` | the arithmetic they share | a person |

`write_steps.py` is not trusted: Lean checks every line it writes, and it cannot touch a statement.

## The job

`job.sh run` stands apart from a row's checks and never holds a row back. When quote.rs or this folder has changed on the branch, it judges
the newest commit and tells the lead what is not PROVED, then again every day until a commit is PROVED. `job.sh status` is red when the
present code was never judged, so a job that stopped running shows. There is no switch to silence it. As a timer of the user's own systemd
(`~/.config/systemd/user/`), then `systemctl --user enable --now price-proof.timer`:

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

- It is about the MIR of the nightly compiler Anneal pins, at optimisation level 0, not about this workspace's compiler and not about the
  shipped binary.
- Anneal's model of Rust is alpha and has had no independent audit; its receipts name the assumptions. No function here takes a reference, so
  the long ones, on memory, are not used.
- It says what the three functions answer. Whether check-in hands them the right numbers is for the tests of check-in.

The functions use `let ... else` and `as` where one would write `?` and `u128::from`: Anneal does not yet take a closure or `ok_or`. Once it
does, the plainer form can come back, with new steps.
