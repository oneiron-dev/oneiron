# linux-scope: run a job in a Linux scope

This pack fills `gpu.scope` through the `linux-scope.host` port. Only the core calls these verbs. The Gate
journals the request before it leaves the vault; the host manages the unit. There are no Settings.

## Verbs
- `linux-scope.describe` takes no arguments and reads the host's scope facts.
- `linux-scope.launch` asks the host to start a scope by key. A pending launch is not proof that it started.
- `linux-scope.look_up` reads the host's observation by key and updates the local journal. A missing unit
  does not undo a confirmed end.
- `linux-scope.stop` asks for a graceful stop by default. A forced stop can follow a pending graceful stop.
- `linux-scope.signal` sends a signal to the scope.
- `linux-scope.output` reads the requested stretch of output as raw bytes.
- `linux-scope.forget` asks the host to forget the scope. The journal keeps a confirmed end across cleanup.
- `linux-scope.outcome` records a conclusive host reply against the matching pending request in
  `linux-scope.journal`.

Launch, stop, signal and forget are guarded host actions. The Gate can check a receipt by key, operation
and act at `GET /scope/receipt`. A `NotKnown` reply confirms forget, but not launch, stop or signal.
An inconclusive receipt never authorizes a second send.

## Refusals
| Word | Meaning |
| --- | --- |
| `linux-scope.input_unreadable` | Unknown entry or input outside the declared form. |
| `linux-scope.answer_unreadable` | The host's answer does not read in the expected form. |
| `linux-scope.host_unanswered` | The host returned a status other than 200 on a read. |
| `linux-scope.journal_unreadable` | A journal row is unreadable, mismatched or outside the call's place. |
