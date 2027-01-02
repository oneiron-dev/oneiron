# feedback: local vault feedback and global anonymous Oneiron feedback

This pack provides two distinct, grant-controlled feedback channels:

## Local feedback (vault-scoped)

- `feedback.local`: file an indexed local `feedback.item` entity at the caller's place (`cx.place`). Supports optional `origin` for idempotent filing without duplicates. Write answers return only `{ item, created_at }` and never user-authored words.
- `feedback.list`: list visible local and/or global feedback records inside the caller's place with deterministic newest-first cursor pagination (`after` / `next`), optional `scope` (`Local`, `Global`, `All`), and optional `category` filtering.
- `feedback.read`: read a single visible local `feedback.item` (including its text document) or `feedback.global_sent` audit row inside the caller's place; refuses `feedback.not_found` for missing or out-of-place items.

Default role presets (`member`, `delegate`, `admin`) include `feedback.local`, `feedback.list`, and `feedback.read`. The Owner can narrow or revoke them via ordinary Grants.

## Global Oneiron feedback (Check-In gated, anonymous)

- `feedback.global`: journal an anonymous JSON claim (`POST /feedback`) on `feedback.endpoint.send` (`Reach::EffectOutside`) to `oneiron.dev` (or the Owner-configured risky vault Setting `feedback.global_host`) carrying ONLY `{ schema, category, title, body, tags }` and optional `client_version`, with `login: None` and zero vault, actor, person, place, call, machine, or receipt identifiers.
- Guarded by the shut risky act power `feedback.power.global` (`Loss::SecretLeaving`), shipped in **no** role preset. When a caller without standing `feedback.power.global` invokes `feedback.global`, the Gate parks the exact call in native Check-In (`ReceiptEnd::Held`) with an open ask freezing the exact `GlobalArgs` payload so the Owner can inspect every word and choose `ApproveOnce`, `ApproveAlways`, or `Deny` before anything leaves.
- Configurable vault-only risky Settings:
  - `feedback.global_host` (default `""` -> `oneiron.dev`): validated bare ASCII hostname (`[a-z0-9.-]`, 1..=253 bytes, no scheme/port/path/credentials/whitespace); invalid values refuse `feedback.invalid_host` before any send.
  - `feedback.global_enabled` (default `true`, strictest `false`): kill switch; when `false`, `feedback.global` refuses `feedback.global_disabled` before any send, even for standing holders of `feedback.power.global`.
- Write answers return only `{ item, queued, request_number }` (recording the journaled request key; delivery proceeds via the host outside HTTP port) and never user-authored words.
