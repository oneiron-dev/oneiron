# timers: an alarm of your own

Arm a timer with words of your own. When it is due you are woken, once, and the wake names the timer.

## Verbs (each is the power a Grant names)
- `timers.arm {words, when}` arms one at the call's place. Answers `{timer, state, next_due}`, as every write does.
- `timers.arm_watch {words, when, program, imports?, language?, value?}` arms a WATCH: a timer that names a callable
  skill (`{"Skill": {"skill": id}}`) or kept program record (`{"Record": {"record": id}}`) written by its armer. At
  each firing the program runs as the armer through `codemode.execute` with nobody present, handed `{"value", "due",
  "at"}`, and answers JSON `{"action": "nothing", "value": ...}` or `{"action": "wake", "words": "...", "value": ...}`.
  On failure it stays armed and wakes the armer once at the first failure of a streak with the error.
- `timers.change {timer, words?, when?}`: new words, a new `when`, or both. What you leave out stays as it is.
- `timers.pause {timer}`: it does not fire until you resume it.
- `timers.disarm {timer}`: it does not fire again, and leaves the list.
- `timers.resume {timer}` sets a paused or a disarmed timer going again.
- `timers.read {timer}`: its words, `when`, state, `next_due`, and `last`: `{due, at, woken}` of its last firing.
- `timers.list`, with no arguments: every timer at the call's place and inside it that is not disarmed, the same of
  each, the next due first. One that has fired for the last time stays on the list until you disarm it.

A timer is its armer's: another caller is refused `timers.not_yours`, and finds it on the list. Name the timer's own
`place` in every call about it; `timers.list` alone reads from a wider one.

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
You are woken by `dispatch.wake`. Its `from` is the timer's own row, whose key is the timer's id: read the timer for its
words. Its cause is that one occurrence, and an occurrence wakes you once.

- **The Owner is asked first.** The wake is work this pack starts by itself, and such work asks, unless the Owner's
  mode row says that reversible work never does. His no is for that occurrence alone (`woken` is false in `last`).
  A timer with a wake that waits for him is not due again until he answers, and pausing, changing or disarming it takes
  that wake back.
- **Late, once.** A timer that came due while the home was down fires when it is up again: once, however many of its
  times have passed, and then at its own times again.

## What a place may bound
Nothing is bounded unless the Owner sets it, for the vault or for a project (the stricter of the two holds):
`timers.count_max`, how many timers may stand at one place, and `timers.period_min_ms`, the shortest period. They are
read when a timer is armed, changed or set going again; one that stood before goes on.

## Refusals
| Word | What to do |
| --- | --- |
| `timers.never_due` | This `when` can never come: a period of 0, a time past 23:59, an unknown zone, a day twice. |
| `timers.no_such_timer` | No such timer stands at exactly this place. Take its `place` from the list. |
| `timers.not_yours` | Another armed it. |
| `timers.too_many` | The place's `timers.count_max` is reached. Disarm one, or ask the Owner. |
| `timers.period_too_short` | The place's `timers.period_min_ms` is longer. |
| `timers.nobody_to_wake` | No person or agent made this call. |
| `timers.not_by_hand` | `timers.fire` is the core's to call. |
| `timers.input_unreadable` | The input is not the verb's form. |
| `timers.no_such_program` | No kept program or skill by that id stands at this place. |
| `timers.not_your_program` | The named skill or kept program was written by somebody else. |
