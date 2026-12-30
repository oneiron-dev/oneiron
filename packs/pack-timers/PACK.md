# timers: an alarm of your own

Arm a timer with words of your own. A plain timer requests one wake per occurrence. A watch runs your
program to decide whether to wake you.

## Verbs
The Admin, Member and Delegate presets include these eight powers, each named for its verb.

- `timers.arm {words, when}` arms one at the call's place. All six caller writes answer `{timer, state, next_due}`.
- `timers.arm_watch {words, when, program, imports?, language?, value?}` arms a WATCH: a timer that names a callable
  skill (`{"Skill": {"skill": id}}`) or kept program record (`{"Record": {"record": id}}`) written by its armer. At
  each firing the program runs as the armer through `codemode.execute` with nobody present, handed `{"value", "due",
  "at"}`, and answers JSON `{"action": "nothing", "value": ...}` or `{"action": "wake", "words": "...", "value": ...}`.
  Arm it for yourself. On failure it keeps its carried value and requests a wake only on the first failure of
  a streak. Read the error in `watch.last_answer`.
- `timers.change {timer, words?, when?}`: new words, a new `when`, or both. What you leave out stays as it is.
- `timers.pause {timer}`: it does not fire until you resume it.
- `timers.disarm {timer}`: it does not fire again, and leaves the list.
- `timers.resume {timer}` sets a paused or a disarmed timer going again.
- `timers.read {timer}`: its armer, place, words, `when`, state, `since`, `next_due`, and `last`: `{due, at, woken}`
  of its last firing. A watch also shows its program, imports, language, carried value and last answer in `watch`.
- `timers.list`, with no arguments: every timer at the call's place and inside it that is not disarmed, the same of
  each, the next due first. One that has fired for the last time stays on the list until you disarm it.
  If a watch's state is unreadable, the list still shows the watch but omits its value and last answer.

Only the armer can read or change a single timer, at its own `place`. The list can show other people's timers
and can be read from a wider place.

## `when`
Moments are milliseconds since the Unix epoch.

    {"At": 1798189200000}
    {"Every": {"period_ms": 3600000, "first": 1798189200000}}
    {"Civil": {"hour": 9, "minute": 30, "zone": "Europe/Berlin", "days": ["monday", "friday"]}}

- `At`: once. A moment that has passed is due at once.
- `Every`: at `first`, then every period. With no `first`, first one period from now.
- `Civil`: at a wall time in a zone, on those days, or on every day with `"days": []`. The zone is spelled as the IANA
  list spells it. A time the clocks skip comes right after the gap; a time they show twice comes the first time.

## When it is due
The core calls `timers.fire` for a plain timer and `timers.fire_watch` for a watch. Both are jobs under the
pack's `timers.fire` power, one occurrence at a time. Only the watch program runs as the armer.

You are woken by `dispatch.wake`. Its `from` is the timer's own row, whose key is the timer's id: read the timer for its
words. Its cause is that one occurrence, and an occurrence wakes you once.

- **The Owner is asked first.** The wake is work this pack starts by itself, and such work asks, unless the Owner's
  mode row says that reversible work never does. His no is for that occurrence alone (`woken` is false in `last`).
  A timer with a wake that waits for him is not due again until he answers, and pausing, changing `when` or disarming it
  takes that wake back.
- **Late, once.** A timer that came due while the home was down fires when it is up again: once, however many of its
  times have passed, and then at its own times again.

## What a place may bound
Both Settings are unset by default. The stricter bound at the vault or project applies. Existing timers keep going.

- `timers.count_max` caps timers at one exact place, including paused timers and watches. Checked when arming
  or bringing a disarmed timer back onto the list.
- `timers.period_min_ms` sets the shortest period, checked when arming, changing `when` or resuming. A civil
  schedule counts as one day; a one-time alarm has no period.

## Refusals
| Word | What to do |
| --- | --- |
| `timers.never_due` | This `when` can never come: a period of 0, a time past 23:59, an unknown zone, a day twice. |
| `timers.no_such_timer` | No such timer stands at exactly this place. Take its `place` from the list. |
| `timers.not_yours` | Another armed it, or you tried to arm a watch for someone else. |
| `timers.too_many` | The place's `timers.count_max` is reached. Disarm one, or ask the Owner. |
| `timers.period_too_short` | The place's `timers.period_min_ms` is longer. |
| `timers.nobody_to_wake` | No person or agent made this call. |
| `timers.not_by_hand` | Only the core fires a timer or watch. |
| `timers.wake_refused` | `dispatch.wake` refused the firing's call. The core retries the occurrence. |
| `timers.no_such_entry` | Unknown timer verb or job. |
| `timers.input_unreadable` | Bad arguments or missing or unreadable watch state. |
| `timers.no_such_program` | No kept program or skill by that id is visible at or inside this place. |
| `timers.not_your_program` | The named skill or kept program was written by somebody else. |
