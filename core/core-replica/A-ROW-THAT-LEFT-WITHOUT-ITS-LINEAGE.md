# A row that left without its lineage — finding page (NO MEND)

Row: `a-row-that-left-without-its-lineage-is-found` (Design, 25 Dec 2026).
Base: `rebuild` at `8b333852a`. The house runs `7b4bf45b15`.
Diff `7b4bf45b15..HEAD`: **zero changes** in `core/core-replica/`, `core/core-memory/src/kinds.rs`, `core/core-memory/src/lineage.rs`, or `hosts/node/src/door.rs`. Every line cited below is identical at `7b4bf45b15` and at `rebuild` head.
Stop rule check: no landed rule or test names a case where a row may stand on a machine without the lineage another machine holds.

## 1. Lines read, in order

1. `core/core-memory/src/kinds.rs:58,83-84` — `memory.document_edit` is `BothStand`; C4 rule: *"A row leaves a machine with its lineage, or does not leave (ARCH-0099 C4)"*; `memory.lineage` travels (`OverLive::Content`, default).
2. `packs/pack-tasks/src/declaration.rs:94-101`, `packs/pack-work-planning/src/declaration.rs:97-130`, `packs/pack-agent-definitions/src/declaration.rs:87`, `packs/pack-code-mode/src/declaration.rs:42,92-94` — exact declarations of the house kinds: `tasks.task`, `memory.document_edit`, `plan.mark`, and `agentdef.form` are `BothStand`; `plan.plan`, `codemode.call`, and `codemode.result` are `LaterStamp`.
3. `core/core-replica/src/behind.rs:275-448` — `units_for_peer`, `units_for_peer_counted`, `units_for_rows`, `keys_for_rows`, `units_at_keys`.
4. `core/core-replica/src/behind.rs:478-785` — `row_unit_for_peer`, `row_unit_if_admitted`, `both_stand_with`, `row_companions`, and `unit_for_peer` (including **lines 654 and 669-676**).
5. `core/core-replica/src/behind.rs:791-885` — `versions_digest_extra` and `holding_digest`.
6. `core/core-replica/src/behind.rs:1009-1035,1150-1245,1439-1515,1733-2945` — `fresh_state_for`, `replacement_rows`, `take_replacement`, `place_both_stand_companions`, `replacement_taken`.
7. `core/core-replica/src/receive.rs:267-295,408-600,670-885,899-1045,1451-1560,1685-2245` — `vault_wide`, `may_carry`, `take_row`, `is_lineage_of`, `rides_beside`, `may_ride`, `Stands`, `take_companions`, `take_companion`, `arriving_lineage_for`, `place_lineage`, `take_both_stand_row`, `take_both_stand_delete_mark`.
8. `core/core-replica/src/versions_beside.rs:550-905` — `for_local_commit`, `resolve_version_lineage`.
9. `core/core-replica/src/copies/image.rs:121-240,496-1360` — `seal_image`, `image_plain`, `restore_over_live`, `restore_opened`, `land_into_empty`.
10. `core/core-replica/src/copies/archive.rs:418-630,1062-1470,1570-2045` — `take_out`, `take_out_judged`, `bucket`, `bring_in`, `bring_in_with_zones`, `approve_retained`.
11. `core/core-replica/src/copies/mod.rs:245-485` and `core/core-replica/src/copies/home.rs:76-185,328-410` — `sanitize_empty_copy_both_stand`, `compared`, `point_at_home`, `what_the_vault_holds`.
12. `core/core-gate/src/receive/send.rs:26-280`, `core/core-gate/src/receive/send/outgoing.rs:121-325`, `core/core-gate/src/receive.rs:650-740,1150-1255`, `core/core-gate/src/open/bring_in.rs:47-235` — Gate's send, chunked outgoing, receive, and archive bring-in paths.
13. `core/core-vault/src/log.rs:61-63` (`log_place()`) and `hosts/node/src/door.rs:2829-2836` (`place_of`).
14. `packs/pack-work-planning/src/body/plan.rs:370-405,520-555`, `packs/pack-agent-definitions/src/body/write.rs:648-735`, `packs/pack-tasks/src/body/moves.rs:55-75`, `core/core-memory/src/lineage.rs:229,446-540,854`, `core/core-memory/src/word_band.rs:405-445`.

## 2. Which way loses the lineage and where

The root fault is ONE early return in `core/core-replica/src/behind.rs:669-676` inside `unit_for_peer`:

```rust
    if row.place == log_place() {
        return Some(Unit::Row(CarriedRow::new(
            key.clone(),
            row.clone(),
            MergeRule::LaterStamp,
            Vec::new(),
        )));
    }
```

Because `unit_for_peer` filters out `TABLE_LINEAGE` as a standalone unit at `behind.rs:654` (`key.table == TABLE_LINEAGE`), a row's lineage can leave a machine ONLY when `row_companions` (`behind.rs:771`) or `both_stand_with` (`behind.rs:774`) attaches it to `CarriedRow::with`. When `row.place == log_place()`, lines 669-676 return before all of the following:
- `TABLE_MARK` / `TABLE_DELETE_MARK` handling (`behind.rs:677`);
- `MergeRule::BothStand` resolution (`behind.rs:707`);
- `kept_out` check (`behind.rs:714`);
- `row_companions` (`behind.rs:771`, which attaches `memory.lineage` and `memory.holders`);
- `both_stand_with` (`behind.rs:774`, which attaches `replica.version_beside`, their lineages/holders, and `replica.versions_seen`).

Any call at the door that omits `--place` (or sends `"place": null`) runs at `core_vault::log::log_place()` (`hosts/node/src/door.rs:2829-2836`, `place_of`). On arrival, `receive.rs:269-275` (`vault_wide` / `may_carry`) admits `log_place()` on every machine in the vault. The row lands via `take_row` or `take_both_stand_row` with `c.with == []`, so `take_companions` / `place_lineage` writes **no `memory.lineage`**. On B, `lineage_held` returns `Held::Ground`, so Memory content tables (`memory.record`, `memory.entity`, `memory.document`) read as ground truth via `admits` (**L1**, `core/core-memory/src/lineage.rs:446-490`), plain tables with `ReaderRule::ReadersOfSources` (`plan.mark`, `codemode.call`) fall back to `level::SEALED` (`core/core-scope/src/reader.rs:259-262`), and `erase_statement` on B misses every one of them (**L2**, `core/core-memory/src/lineage.rs:854`). Even a later redaction of the source on A does not heal or seal B.

Every way a row can come to a machine, tested in `core/core-replica/src/a_row_that_left_without_its_lineage_tests.rs`:

| Way | Code path | At world place (`!= log_place()`) | At `log_place()` | Test |
| --- | --- | --- | --- | --- |
| Full pass | `units_for_peer` -> `unit_for_peer` -> `receive` | Kept | **Lost** (`behind.rs:669-676`) | `the_full_pass_and_a_rows_lineage` |
| Pass by changed keys | `units_for_rows` (`keys_for_rows` + `units_at_keys`) -> `unit_for_peer` -> `receive` (and `Gate::outgoing`) | Kept | **Lost** (`behind.rs:669-676`) | `the_pass_by_changed_keys_and_a_rows_lineage` |
| Versions-beside (`BothStand`) | `unit_for_peer` -> `take_both_stand_row` / `place_lineage` | Kept (live & beside) | **Lost** (drops live lineage, `version_beside`, `versions_seen`, beside lineage; downgrades rule to `LaterStamp`) | `the_versions_beside_way_and_a_rows_lineage` |
| Copy / restore: saved image | `seal_image` -> `land_into_empty` and `restore_over_live` (also home handover `hand_over`/`adopt`) | Kept | Kept (`image_plain` copies `every_row()`) | `a_copy_or_restore_of_a_store_and_a_rows_lineage` |
| Copy / restore: fresh state (other way found) | `fresh_state_for` -> `units_for_peer` -> `take_replacement` | Kept | **Lost** (`behind.rs:669-676`) | `a_copy_or_restore_of_a_store_and_a_rows_lineage` |
| Single-row fetch (other way found) | `row_unit_for_peer` (`behind.rs:478`), `row_unit_if_admitted` (`behind.rs:527`, `Gate::serve_peer_read`) | Kept | **Lost** (`behind.rs:669-676`) | `a_copy_or_restore_of_a_store_and_a_rows_lineage` |
| The move's import (vault archive) | `take_out` -> `bring_in` (own) and `bring_in` + `approve_retained` (retained) | Kept | Kept (`kinds/memory.lineage.jsonl`, `BringInStep::PlainLinks`) | `the_moves_import_and_a_rows_lineage` |

## 3. Why 3 of 4 `agentdef.form` rows kept lineage and 1 did not

The fault depends on `row.place == log_place()`, **not** on kind (`each_lossy_kind_of_the_house_and_its_lineage` proves `codemode.call` also loses its lineage when placed at `log_place()`, while `agentdef.form` keeps its lineage at any world place).

- `agentdef.save` writes `agentdef.form` at `cx.place` (`packs/pack-agent-definitions/src/body/write.rs:719-722`). Three of the four `agentdef.form` rows were saved with an explicit world/company `--place` (`row.place != log_place()`), so `unit_for_peer` reached `row_companions` and delivered their lineages to B. The fourth was saved at the vault's default place (`log_place()`, `--place` omitted), so `behind.rs:669-676` stripped its lineage.
- The other 50 lost rows fit the exact same cause: `plan.cut` writes `plan.plan` at `self.cx.place` (`packs/pack-work-planning/src/body/plan.rs:372`), and `plan.apply` writes `plan.mark` (`plan.rs:525`) plus 24 `tasks.task` entities and their 24 `memory.document_edit` brief rows at `plan.place` with `written_from = [plan.key]` (`1 + 1 + 24 + 24 = 50`). One `plan.cut` + `plan.apply` at `log_place()` plus 1 `agentdef.form` at `log_place()` equals the house's 51 lost lineages, while the 3 world-placed `agentdef.form`, 2 `codemode.call`, and 3 `codemode.result` rows equal the 8 kept lineages.

## 4. Could the "caught up" digest have seen it?

**No.** `holding_digest` (`core/core-replica/src/behind.rs:791-885`) hashes each `Unit::Row`'s key, row, own `holders` list, and `versions_digest_extra`, and explicitly excludes lineage (*"not lineage (sealed may differ by machine, ME-7)"*, `behind.rs:794`). Both for rows at `log_place()` (where `unit_for_peer` emits identical `with: Vec::new()` units on A and B) and in general (even if `with` carried lineage on A and none on B), `holding_digest(A -> B) == holding_digest(B -> A)` and both machines record `CaughtUp` right over missing lineages (`the_full_pass_and_a_rows_lineage`, `each_lossy_kind_of_the_house_and_its_lineage`).

## 5. Could the house's B have been filled by the losing way?

**Yes.** Any peer sync from A to B — initial full pass (`units_for_peer` / `Gate::outgoing`), changed-keys catch-up (`units_for_rows`), or behind-an-erase replacement (`fresh_state_for` -> `take_replacement`) — produces this exact state whenever the 51 rows sit at `log_place()` and the 8 kept rows sit at non-`log_place()` places. By contrast, a saved image (`land_into_empty` / `restore_over_live`) or vault archive (`bring_in`) taken after those rows existed on A would have kept all 59 lineages.

**What would tell (ask Nyx, counts only):**
1. How B was filled (paired live sync / `Gate::outgoing` / `take_replacement` vs image/archive restore, and whether the 51 rows were written on A after any initial restore).
2. On the stopped copies, how many of the 51 lost rows vs 8 kept rows have `row.place == core_vault::log::log_place()`. If 51/51 lost rows sit at `log_place()` and 0/8 kept rows do, `behind.rs:669-676` is confirmed directly on the house.

## 6. What a mend would have to touch (NO MEND made here)

1. **`core/core-replica/src/behind.rs:669-676` (`unit_for_peer`)**: remove the early `if row.place == log_place()` shortcut. Instead let `log_place()` rows flow through the normal mark, `BothStand`, `kept_out`, `row_companions`, and `both_stand_with` paths, treating `row.place == log_place()` as vault-wide in the carriage (`behind.rs:717`) and `level_holds` (`behind.rs:759`, and `admits_world` for marks at `behind.rs:678`) checks — matching `receive.rs:269` (`vault_wide`).
2. **`core/core-replica/src/behind.rs:791-885` (`holding_digest` & `versions_digest_extra`)**: hash **presence** of `memory.lineage` (e.g. a boolean for `lineage_key(&c.key)` and per `version_beside`, never the lineage body or seal so ME-7 stays intact), so `CaughtUp` cannot hold while one machine has a row's lineage and the peer does not.
3. **`core/core-replica/src/a_row_that_left_without_its_lineage_tests.rs`**: invert the pinned-fault assertions so every path asserts lineage arrival, L1/L2 enforcement, and `holding_digest` disagreement when lineage is absent.
4. **Operational check (Design decision)**: decide whether `hosts/node/src/door.rs:2829-2836` should continue defaulting omitted `--place` to `log_place()` for content verbs. On existing vaults like the house, once (1) and (2) land, a full pass from A to B will re-send the `log_place()` rows with their lineages in `with`, and `take_row` / `take_both_stand_row` (`Stands::Same` with local lineage `None`) will backfill the 51 missing lineage rows on B automatically.
