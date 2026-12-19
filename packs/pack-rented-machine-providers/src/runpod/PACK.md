# rented.runpod

A finite public-check filler of gpu-jobs' port `gpu.rent` at RunPod. It rents one pod for one key
of gpu-jobs, runs only a scanned public package with a public model designation, and keeps every
bound on price, run length and spend in the issuer's policy, read again on each call. Nothing of it
connects an account or holds a login: its requests carry none.

## The policy: `rented.runpod.policy`

A map, set by the Owner (a risky key: the Owner, or a Grant of his that names it). Any key not
listed here refuses (`rented.runpod.forbidden_field`); a key of the wrong type refuses
(`rented.runpod.bad_policy`).

- `owner_cents` (whole number): the campaign ceiling, in cents. Not clamped. Missing: nothing is
  asked of RunPod (`rented.runpod.no_cap`). A zero ceiling rents nothing.
- `rate_cents`: the highest listed rate taken, in cents an hour. Missing: no bound of that kind.
- `run_min_ms`, `run_max_ms`: the shortest and the longest run. Missing: no bound of that kind.
- `committed`, `outstanding`: the issuer's own facts, in cents (missing: 0). This filler never
  writes the policy.
- `permission`: a narrower bound, in cents. `grant_until`: the end of the issuer's grant, in ms
  since the epoch; a pod never outlasts it.
- `classes`: a list of allowed class names (an empty list allows all catalogue classes). When the
  caller passes `""` or `"any"`, `classes` is an allow-list only, never an ordering preference.
- `package`: the scanned public package's name (text). `public_package` must be true.
- `model`: the public model designation (text). `public_model` must be true.
- `reproducible` and `stream` must both be true: the run streams the bytes it must bring home.

A field that reads as a secret refuses (`rented.runpod.secret_field`), before anything is sent.

`rented.runpod.max_open` (default 2) bounds the leases of this filler still open;
`rented.runpod.max_new` (default 2) every lease it ever made, closed ones included.

## The wire

One GET of RunPod's snapshot (`catalogue` rows `{class, region, cents}`, `expires`, `end`,
`balance`, `pods` `{account, key, id, rate}`, `bills` `{id, cents}`); one paid POST
`{account, key, class, region, stopAt, package, gpuCount, scratchGiB, stream}` (empty headers and
query) under RunPod's idempotency key `(account, key)`; one DELETE of the pod its path names.
`gpuCount` is the order's single `DeviceClaim.count` (1) and `scratchGiB` is
`ceil(Request.disk_mib / 1024)` from the quote's request. A snapshot past its `expires`, without
RunPod's guarantee that it ends a pod at its `stopAt` (`end`), or without a verified `balance`
rents nothing.

## Candidates and money

For `""` or `"any"` class the lowest eligible listed rate among allowed classes comes first (ties
by class, then region); for an explicit caller list, eligible caller order holds. A listing at 0 is
unpriced and never taken; one above `rate_cents` is not eligible. Quote returns `RentTerms` with
`rate` per second in cents rounded up (never 0). Up creates only the quoted `(class, region)` and
reserves the dearest eligible candidate (`priced`).

The overhead from the quote to the end is startup and teardown: 0.25 h + 0.35 h + 0.15 h, 2 700 000
ms. The run bounds apply to `ends_at - quoted_at - 2_700_000`. The opening amount is the charged
rate of `priced` over `ends_at - quoted_at`, rounded up to the cent, plus a cent: 100 cents an
hour, 40 GiB and a run of 0.5 h open at 135 cents, and book `ceil(opening * 1.05 + 2)` = 144.

The headroom is the least of `owner_cents - (committed + this filler's committed)`, the verified
balance less `(outstanding + this filler's open bookings)`, and any narrower `permission`. A lease
is open from its POST until its bill is measured, closed after; open leases count `booked` on both
sides, closed leases count `measured` against `owner_cents`. A change of the policy binds at the
next call.

## The pod's end

The POST names an absolute `stopAt`: a late boot shortens the run and never moves it. Beside it the
guard, a job of the pack's own, is armed at most 30 s ahead on create and on each firing until the
bill is measured, then disarms. It stops a pod at or past its `stopAt`, one a Down asked to end, or
one RunPod bills above its listed rate + 5 % + a cent an hour, sending at most one DELETE per pod.
A pod is gone only once RunPod no longer lists it; its bill is taken unclamped once gone.

A create whose answer is lost correlates on restart by `(account, key)` and stored id without
duplicate creates and without advancing to another candidate. Once the bill is measured, `look_up`
and `down` answer from the stored row and send nothing.

`rented.runpod.statement`, asked with gpu-jobs' look-up form (the key and the account), shows a
lease's `opening`, `booked` (reserved), `measured` (billed, null until RunPod bills it once gone)
and `priced` (the dearest eligible listed rate, in cents an hour), each apart.
