# Physics reads for recall plans

`recall_physics` is opt-in. Install it to use these read verbs directly or as the
`read` of a leg of `recall.ask`. Each needs its own power and `memory.read`.
The input is `recall.form.arm_asked`; the output is `recall.form.arm_rows`
(keys and positive scores, best first, not the underlying text).

Under `recall_physics.arm.`:

- `phys_embed` compares four-band spinors whitened in this room. `phys_embed_slater`
  penalizes redundant hits. `phys_ridge` uses two Ridge solves (0.18 and 0.90).
- `local_ridge_qproj` fits the question to the first 16 `phys_embed` hits,
  adds the normalized positive projection to the question and rescores the
  first 128 hits. Set `lam` (default 1.0) and `eta` (0–2, default 0.35).
- `causal_chol_ridge` uses a forward Cholesky solve on the first 48 hits.
  Each hit discounts overlap with earlier hits; later hits cannot lower the
  first score. Set `lam` (default 0.50) and `beta` (0–1, default 0.55).
  Both local ridges take `lam` in 0.05–10 and use only hit-sized systems.
- `phys_maxsim` compares overlapping passages with an extra lemma band.
- `phys_prf_r2` expands the question with visible seeds and rare shared lemmas.
  Without visible seeds it starts with its own `phys_embed` hits.
- `physics_triband` combines exact, prefix and morphological Wilson paths,
  local wave packets, temporal propagation and diverse selection.
- `physics_sleep` shortlists consolidated valleys and their session neighbors
  in rooms of 4–2048 rows. `physics_seeded` strengthens visible anchors and their
  neighbors before selection. Without valleys or visible seeds respectively,
  these use the ordinary tri-band search.
- `physics_fast` uses a single core-band pass without propagation.

Every call builds its own corpus from the act's visible records, claims and
entities (including visible document text). There is no persistent index or
cross-reader cache. Erased or unseen rows contribute no statistics. Seeds are
never returned. A blank question gives an empty answer. Kinds, places and time
windows narrow the corpus. A scan cut, deadline or result cut sets `stopped_at_limit`.

Ask for up to 512 rows (default 64). String options in `with`: `max_corpus`
1–4096 (default 2048), `dim` 64–1024 rounded up to a power of two (default 512,
256 above 1024 rows), `bg_rank` 4–24 (default 12), `pauli_lam` 0–2 (default
0.55 for `phys_embed_slater`), `channels` 16–128 (default 64 for tri-band).
