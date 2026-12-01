# What this crate ports from the old code, for the spine builder

The pure rules of the pack, ported ahead of its first build: values in, values out, no row, no clock, no core call.
Old paths are relative to the old repository at commit fc850abbb26; lines are `wc -l` there. `I` is the spine's id of
an address (or of a person, a world, a relationship), any `Copy + Ord` value; a moment `at` is a `u64` in the unit
of `identity.release.hold` (seconds): the spine hands in `cx.at` converted to it. Every refusal has `.word()`.

## One line per module

- `address_form` (DONE) | from `crates/oneiron-authority/src/channel_address.rs` lines 1-339 (the normal form the
  old `channel_identity/record.rs` builds every row with; no row of the brief names the file) and the bounds of
  `record.rs` `validate` (lines 373-397) | `parse_mailbox(&str) -> Result<Mailbox, AddressRefusal>`,
  `normalize_mail_domain(&str) -> Result<String, AddressRefusal>`, `normalize_platform(&str) -> String`,
  `normalize_address(platform: &str, raw: &str) -> String`, `check_row_names(platform: &str, address: &str) ->
  Result<(), AddressRefusal>`, `AddressKey::of(platform: &str, address: &str) -> AddressKey` (`.platform()`,
  `.address()`; serde) | not kept: `ChannelKey`/`AssignmentAddress::from_stored` (a stored key is read back through
  serde of `AddressKey`, never spelled by hand) | 5 tests.
- `address_life` (DONE) | from `crates/oneiron/src/channel_identity/lifecycle.rs` 1-424, `record.rs` 414-476 (the
  step and its moment), `transition.rs` 127-167 (laws B and K), `binding.rs` 114-141 (the lane), `auth_mode.rs`
  1-34, `custody.rs` 310-414 (the auth mode a shape needs, the inbound disposition, the send capability),
  `crates/oneiron-authority/src/channel_identity_shape.rs` 1-100 | types `AddressShape`, `FulfilmentLane`,
  `AuthMode`, `AddressState` (`Requested`, `Pending(lane)`, `Active`, `Rotating`, `Released`, `HeldBack { until }`,
  `Ended { held_back_until }`; serde), `AddressStep`, `HoldWindow { min_secs, max_secs }`, `AddressLife { shape,
  state, changed_at }` (serde), `Inbound` | `AddressLife::requested(shape, at) -> AddressLife`,
  `.step(step, at, window: HoldWindow) -> Result<AddressLife, LifeRefusal>`, `.check_birth(auth) -> Result<(),
  LifeRefusal>`, `.check_stored(auth) -> Result<(), LifeRefusal>`, `.inbound() -> Inbound`, `.may_send(login_covers_send:
  bool) -> bool`, `.asserts_live_login() -> bool`; `AddressStep::asserts_live_login(self) -> bool`; `hold_until(at,
  hold_secs) -> Result<u64, LifeRefusal>`; `required_auth_mode(shape) -> Option<AuthMode>`; `AddressState::word()` |
  how the spine calls a release's hold: `let until = hold_until(at, hold)?; life.step(AddressStep::HoldBack { until },
  at, HoldWindow { min_secs: hold, max_secs: None })` with `hold` the value of `identity.release.hold` | 7 tests.
- `assignment` (DONE) | from `crates/oneiron/src/channel_identity/assignment.rs` 167-378 (`by_assignment`,
  `conflicts`, the retained hold), `transition.rs` 155-161 (law K), `assignment/delete.rs` 21-50 (an erased row
  routes nothing) | `KeyHolder<I> { id, life, erased }` | `holds_key(&AddressLife, at) -> bool`,
  `check_claim(claimant: &I, claimant_life: &AddressLife, holders: &[KeyHolder<I>], alias_of_another: bool, at) ->
  Result<(), AssignmentRefusal>` (`identity.held_back` inside the hold), `check_key_kept(&AddressKey, &AddressKey) ->
  Result<(), AssignmentRefusal>`, `route_inbound(holder: Option<&KeyHolder<I>>, predecessor: Option<&KeyHolder<I>>)
  -> Option<I>` | 6 tests.
- `passport` (DONE) | from `crates/oneiron/src/thread_passport/vault_doors.rs` 37-130 (a replay is the same row)
  and 199-236 (the sticky mask), `thread_passport/graph.rs` 17-37 and 244-260 (the pin key, one logical row),
  `crates/oneiron-store/src/write_envelope/thread_claim/mod.rs` 145-217 and 228-240, 385-400 (the message id and
  thread key forms, the mask, the decision) | `ThreadMask<I> { address, speaker, facet }` (serde),
  `PassportSeen<I, R> { mask, message_id, observed_at, recorded }` (`recorded`: the spine's sortable order of
  recording), `MaskDecision<I>` (`Unset`, `Keep`, `Conflict { pinned, requested }`) | `normalize_message_id(&str) ->
  Result<String, PassportKeyRefusal>`, `check_thread_key(&str) -> Result<(), PassportKeyRefusal>`,
  `sticky_mask(&[PassportSeen<I, R>], requested: Option<ThreadMask<I>>) -> MaskDecision<I>`,
  `logical_passports(&[PassportSeen<I, R>]) -> Vec<&PassportSeen<I, R>>`, `passport_is_new(&[PassportSeen<I, R>],
  address: &I, message_id: &str) -> bool` | 4 tests.
- `selection` (DONE) | from `crates/oneiron/src/channel_identity_selection/selection_resolution.rs` 1-314,
  `thread_mask.rs` 1-38, `crates/oneiron-verb-wire/src/channel_identity_selection/selection_rules.rs` 40-130 (a
  row's form, where it applies, its precedence, the check of the whole set), `selection_resolution.rs` there 129-195
  (the scope ladder), `crates/oneiron-authority/src/channel_selection_vocabulary.rs` (the relationships, the faces,
  the token form) | `Relationship`, `Face`, `RuleScope<I>` (`Vault`, `World(I)`, `Space(String)`, `Brief(String)`,
  `Relationship(I)`), `SelectionRule<I> { id, relationship, scope, face, pinned_address, priority, enabled,
  updated_at }` (serde: the item form of `identity.select.rules`), `Candidate<I> { address, face, active }`,
  `ThreadPin<I> { thread, address, facet }`, `Selected<I> { address, facet, face, rule }` | `default_rules() ->
  Vec<SelectionRule<I>>` (the Setting's default), `compile_rules(&[SelectionRule<I>]) -> Result<Vec<SelectionRule<I>>,
  SelectionRefusal>`, `select_address(rules, relationship, scopes: &[RuleScope<I>], candidates: &[Candidate<I>],
  thread_pin: Option<&ThreadPin<I>>) -> Result<Selected<I>, SelectionRefusal>`, `is_selection_token(&str) -> bool` |
  every "nothing fits" refusal has the word `identity.none_fits` | 5 tests.
- `alias` (DONE) | from `crates/oneiron/src/channel_identity/alias.rs` 1-263 | `AliasSeen<I> { address, key }`,
  `AliasAdd` (`New(AddressKey)`, `AlreadyHeld`) | `check_alias_add(address: &I, own: &AddressKey, alias: &str,
  key_held: bool, aliases: &[AliasSeen<I>]) -> Result<AliasAdd, AliasRefusal>`, `alias_route(&[AliasSeen<I>],
  &AddressKey) -> Option<I>`, `alias_held_by_another(&[AliasSeen<I>], &AddressKey, &I) -> bool` | 2 tests.

## Rules of the old files not kept as they were, and why

- The never-recycle hold of an address of the vault's own was FOREVER in the old code (a self-held row held its key
  in every state, tombstone and erase included). The brief's `identity.release.hold` makes it the hold's length:
  `assignment::holds_key` frees a held-back or ended address of the vault's own at `held_back_until`
  (`// CHOICE[chid-3]`). To keep that hold whole, `Ended` keeps the moment its hold ends.
- The hold's window came from the manifest's wait row, resolved per holder and capped by the vault row, with a
  "shipped" mark when no row stood. Now it is the one Setting at the vault: `HoldWindow` keeps the floor and the
  optional ceiling as parameters; the holder-scoped row and the "shipped" receipt mark have no place to come from.
- The custody proof bound to the writing transaction (`DelegatedCustodyProof`, law C, `step_with_wait` refusing a
  delegated row outside the vault door): the spine proves the login in custody (G18) before it stores a row for
  which `asserts_live_login()` holds or takes a step for which `AddressStep::asserts_live_login()` holds.
- The binding's form (an actor with an optional facet, or a vault with a non-zero id) and "the facet names a FACET":
  the person an address speaks for is the row's person id now; the facet check reads a row, so it is the spine's.
- `claim_bodies` / `claim_value` (thirteen claim heads), the retained retracted heads by `valid_to`, the slot and
  `ERASED` tables, the pending re-keys behind a process lock, `rebuild`: the row of `identity.address` and its state
  replace them (brief, section 3). The erased mark is `KeyHolder::erased`, read by the spine.
- Selection: the rule set's revision counter and `FIRST_STORED_REVISION`, the schema version, the writer classes and
  `agent_amendable` / "an agent cannot lock a rule" (ruling (a)); a stale change is refused by Setting (FIX 3520).
  The candidate's `shape` is not carried in `Candidate` / `Selected`: the spine has the row.
- The thread passport's joining of messages by References and In-Reply-To (`MessageComponents`, the alias edges of
  threads, `resolve_thread_alias`, `MAX_THREAD_ALIAS_HOPS`): not ported, the thread is `mail`'s or `channels`' row
  (brief, section 3). The brief writes "the earliest observed claim pins the mask"; the old code pins the FIRST
  RECORDED and reports earlier-observed evidence as a conflict, never a flip. `sticky_mask` keeps the old rule; the
  spine chooses `recorded` (with the core refusing a second writer's stale batch, NEW need GA-6).
- New ceilings in code, set high, each named in its refusal: 10,000 rule rows, 10,000 candidates, 1,000 scopes of
  one selection. The old duplicate scans (candidates, rule ids) were quadratic and are sets here.

## Left for the spine

- `crates/oneiron/src/channel_identity/sender.rs` (379): every rule reads rows, the policy or the Grant at the
  address (G20). Two rules to keep there: two eligible addresses for one connector and person is a refusal
  ("ambiguous sender"), never a pick; a candidate list keeps an inactive address (so a pin on it is refused, not
  replaced) and drops an erased one.
- `record.rs` constructors: a requested row (normal form through `AddressKey::of`, auth `ApiKey`), a delegated row
  (auth `OAuth`, custody proved), the home address inside the vault (platform `own_app`, address
  `own_app:<id in hex>`, `OwnHandle`, born `Active`, auth `Local`).
- `transition.rs` `resolve_quarantine_window_in_txn`: read `identity.release.hold` at the step.
- `thread_passport/storage.rs` and `vault_doors.rs` writes: the passport's owner must be a live address
  (`require_channel_identity`); the passport row's write; the owner's change of the pin (`identity.pin`).
- `alias.rs` reads: which alias rows are live (active, not stale, auto or approved, not deleted, of an address whose
  row reads); add and remove as rows that leave history.
- `assignment/delete.rs` FIX 6424 part 3 (an erased address's lifecycle receipts go): the core's erase.
- REWRITE rows (not this run's by the brief): the standing from signals (`identity_reputation.rs`, the old
  `stalwart/reputation.rs` thresholds; the brief's `identity.standing.marks` and `.warmup`), the declaration, the
  rule rows as a Setting, the verbs that get, bind, rotate and release an address.

## The three numbers (on the builders' machine, load about 50 on 30 threads)

- Lines of Rust: 1,271 code (with doc comments) and 454 tests, in 7 files; the PORT rows they stand for are 4,410
  old lines (1,544 + 946 + 926 + 731 + 263) plus the 339 of `channel_address.rs`.
- `cargo check -p pack-channel-identity` after a one-line edit: 0.38 s and 0.44 s; the unit tests after a one-line
  edit, built and run: 0.73 s (29 tests).
- No outside crate.
