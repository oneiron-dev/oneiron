# pack-calendar: the pure modules ported ahead of the first build

(The pack's first build, its declaration, its body and its gate are in `NOTES.md`. This page is the earlier port's
list of the pure modules, as that run wrote it; its list "Left for the spine" is answered there.)

This run ported only what takes values and gives values (the brief `calendar.md`, section 3). No declaration, no
body, no verb, no job and no test through the Gate: those are the spine's. Old paths are relative to the old
repository at fc850abbb26; `C/` is `crates/oneiron/src/calendar/`. Lines are code (doc comments included) and
tests, counted on the builders' machine.

## One line per module

| Module | Old file and lines | Public functions and forms | Rules not kept, and why |
|---|---|---|---|
| `ics` (COPY) | `C/ics/mod.rs` 55, `parse.rs` 731, `parse/properties.rs` 183, `emit.rs` 414, `calendar_timezone.rs` 205 | `parse_ics_feed(&[u8]) -> Result<ParsedIcsFeed, CalendarError>`; `invite_identity(&[u8]) -> Result<InviteIcsIdentity, _>`; `ics_calendar_timezone(&[u8], uid: &str) -> Option<String>`; `ics_calendar_property_values(&[u8], uid, name) -> Option<Vec<String>>`; `plain_zone_name(&str) -> Option<&str>`; `push_collection_zone_line(&mut String, zone, line_end)`; `ics_vtimezone_tzid(&str) -> Option<String>`; `ics_with_calendar_timezone(&[u8], Option<&str>) -> Vec<u8>`; `emit_imip_ics(&ImipEmitRequest) -> Result<Vec<u8>, _>`; `emit_imip_ics_with_organizer_zones(&ImipEmitRequest, &[String]) -> Result<Vec<u8>, _>`; `CalendarInviteMethod` (from `oneiron-records` `calendar/invite/payload.rs` 8 to 30) | The VEVENT content hash is the core's `file_hash` (BLAKE3), not SHA-256: one hashing mechanism. `persist_imip_blob` writes the vault: left for the spine. NEW refusals: `MAX_ICS_BYTES` (32 MiB) and `MAX_ICS_NESTING` (8) on every parse of outside text, each with a test (the parser recurses per level). |
| `tz` (COPY) | `C/tz.rs` 309 | `wall_to_utc(&WallTime, tz: &str) -> Result<u64, CalendarError>`; `utc_to_wall(u64, &str) -> Result<WallTime, _>`; `ResolvedTimeZone::new(&str)`, `.offset_minutes_at(u64) -> Option<i16>`, `.carrier_to_utc(u64) -> Option<u64>`; `local_minute_of_day_at(u64, i16) -> u16`; `MAX_SUPPORTED_UTC` | None. |
| `windows_zones` (COPY) | `C/windows_zones.rs` 163 | `iana_of_windows(&str) -> Option<&'static str>` | None; the 142 zone names stay data. |
| `calendar_error` | `C/mod.rs` 91 to 193 | `CalendarError` (zone, wall time, gap, range, rule, window, parse, emit, invite refused, claim value, selector) | The fetch, custody, ingest and identity variants belong to the body: left for the spine. No `thiserror`: `Display` by hand. |
| `claim_values` | `C/claims/values.rs` 305, `C/claims/predicates.rs` 90 to 94 | the value forms with their tokens (`CalendarTimeKind`, `CalendarBusyTransparency::from_ics_transp`, `CalendarOrigin`, `CalendarStatus`, `CalendarStatusBasis`, `CalendarWallTimeValue`, `CalendarSeriesMasterValue`, `CalendarSeriesExceptionValue`, `CalendarSuccessorValue`, `CalendarAttendeeValue`, ...); `attendee_address_identity(&str) -> String` | An entity is named by the contract's `EntityId` (`core_pack_api::rows::memory`), a claim by its `ClaimId`. The passport forms (old `oneiron-verb-wire`) and the replay evidence: left for the spine. |
| `claim_checks` | `C/claims/codec.rs` 145 to 340 and 554 to 645; `predicates.rs` 81 to 85 | `check_bounded_text`, `check_rrule_text`, `check_wall_time(&start, Option<&end>)`, `check_series_master`, `check_series_exception`, `check_attendee`, `check_meeting_link`, each `-> Result<(), CalendarError>`; `MAX_TEXT_BYTES` 512, `MAX_RRULE_BYTES` 2048 | The key-set and token checks of the `rmpv` codec are the typed forms and the contract's strict reader. The 512 bytes stay for the short fields only; the description never passes here (brief section 9). |
| `series` | `C/series/expansion.rs` 647, `reseed.rs` 202, `keys.rs` 105, `mod.rs` 70, `tests.rs` 271 | `expand_window(rule, SeriesDtStart, TimeRange) -> Result<Vec<u64>, _>`; `expand_window_page(.., resume: Option<ExpansionCursor>, step_budget: usize) -> Result<ExpansionPage, _>`; `expand_window_shifting_gaps_page(..)`; `expand_window_carried(.., carried, next_from) -> Result<(Vec<u64>, Option<ExpansionCursor>), _>`; `expand_master_window`; `civil_rule(&str, all_day) -> String`; `civil_start_key(CalendarWallTimeValue) -> Option<u64>`; `mask_master_exceptions(EntityId, uid, Vec<u64>, &[CalendarSeriesExceptionValue]) -> Vec<u64>`; `TimeRange` (inclusive) | A page ended at a deadline read from the clock; it now ends after a caller's step budget (checked every 1,024 steps, as before). The advisory log at 100,000 steps is dropped (no logging in a pack); both numbers stay as constants. `expand_window` itself keeps "never truncated": the caller's window is its bound; a read uses the page with a budget. |
| `event_facts` | `C/query/facts.rs` 167 to 769 (and `event_row_of` 874 to 893) | `reduce_event_facts(&[ProjectedClaim], Hold) -> Option<CalendarEventFacts>`; `CalendarClaimValue`, `CalendarFactKind`, `LaneFact`, `Hold`; `CalendarEventFacts` (`blocks_time`, `is_cancelled`, `origin`, `series`, `uids`, `civil_projector`, `civil_extent`, ...); `CalendarEventRow::new(EntityId, stored: (u64, u64), facts)`; `CivilProjector::span`; `civil_envelope`; `CIVIL_REACH_SECS` | Claims arrive decoded (`CalendarClaimValue`) instead of read; the caller hands only `calendar.*` claims (the old exact-table check of the predicate is the kinds the pack declares). The row's name and claim ids (FIX 5485) are read by the spine. |
| `occurrences` | `C/query/occurrences.rs` 293, `C/query/civil.rs` 34 | `occurrences(&CalendarEventRow, TimeRange, &[exceptions], &withheld, &mut SeriesCursors) -> Result<Vec<TimeRange>, _>`; `civil_starts(..)`; `civil_occurrences_named(..)`; `civil_span(all_day, start, Option<u64>) -> Option<CalendarCivilSpan>`; `SeriesCursors::expand` | An expansion failure passes through as its own `CalendarError` (the old code turned it into "projection failed"); still never an empty answer. |
| `busy` | `C/freebusy.rs` 354; `C/query/service.rs` 32 to 43, 387 to 398 | `busy_union(&BusyRows, &[CalendarSel], TimeRange, Option<&mut BTreeSet<EntityId>>, &mut [SeriesCursors; 2]) -> Result<BusyUnion, _>`; `normalize_busy(Vec<BusyInterval>) -> BusyUnion`; `matches_selectors`; `validate_selectors` | The listing of FIX 4777 names the EVENTs kept; the claim ids read with each are the spine's. The exception listing groups by master once (the old code filtered the whole list for each series). The reads, the receipt and the page of slices under a deadline are the spine's (a19). |
| `disclosure_rung` | `crates/oneiron-records/src/booking/disclosure_rung.rs` 11 to 230 | `DisclosureRung` (`narrower`, `as_str`, `parse`); `project_at_rung(&[EventRow], DisclosureRung) -> Option<RungProjection>` | Which rung an audience holds (the standing grant, the surface ceiling `SurfaceClass`, the default rungs) decides who may: the Gate's, G36. The `Slots` rung answers `None`: its mask is booking's solver's (the old code refused a missing mask). |
| `passport_decision` | `C/passport/feed_diff.rs` 122 to 152, 275 to 307; `C/invite/admission.rs` 29 to 39, 286 to 323 | `classify_passport(Option<EntityId>, Option<PassportHead>, sequence: u32, hash: [u8; 32]) -> PassportDecision`; `classify_invite_revision(CalendarInviteMethod, sequence: u32, live: Option<PassportHead>, hash: [u8; 32]) -> Result<InviteRevision, CalendarError>` | The UID resolution and the read of the live passport are the spine's. The invitation law is kept whole (mint at 0 by a request, then strictly up; an equal revision with equal content is a replay). |
| `import_values` | `C/ingest/property_claims.rs` 21 to 26, 137 to 219 | `import_claim_values(&ParsedVEvent) -> Vec<CalendarClaimValue>`; `check_import_values(&[CalendarClaimValue]) -> Result<(), _>` | The cap of 500 admissions for each pass (FIX 11997) is not carried (brief, DROP). The reconciliation against live claims is the spine's. |

Numbered fix comments guarded by a named test here: FIX 11998, 12169, 16174, 16568 (`series::tests::fix_*`), 9653,
17868, 17869 (`occurrences::tests`), 4777 (`busy::tests`). The old tests of `C/ics/`, `C/tz.rs` and `C/series/tests.rs`
are carried as they were.

## Left for the spine (every PORT or COPY row, or part of one, not taken)

- One kind with a required origin: `C/origin.rs` (635): it writes the event with its origin claim and edge. Not pure.
- The reads over a window: `C/query/service.rs` (398), `window.rs` (357), `pages.rs` (267), `passport.rs` (116),
  `mod.rs` (61), `requests.rs` (10; its 200 is the Setting `calendar.search.page_size`), and `facts.rs` lines 1 to
  166 and 770 to 963 (the two read lanes, the receipt, the visits): they read rows through Memory; the page cursor is
  the core's (a19).
- Passports: `C/passport.rs` (765) and the rest of `feed_diff.rs` (index, resolve, revise in a transaction): rows and
  a side table; `C/passport/masked_key.rs` (239): it reads custody (the Secret notion), and the #10347 check of
  `calendar.account.attach` needs it.
- The invitation: `C/invite/hygiene.rs` (670; whom a file may go to: reads threads, bookings and Grants: who may),
  the rest of `admission.rs` (333; its UID/SEQUENCE law is `passport_decision::classify_invite_revision`), `payload.rs` (126), `mime.rs` (114), `mod.rs` (99), `publication.rs` (48): rows, the outbound
  ledger and the send. The rendering itself is `ics::emit_imip_ics`, done.
- The import's rules: `C/ingest/admission.rs` (774), `absence_sweep.rs` (122), `connector.rs` (354),
  `host_cancel.rs` (430), `import_claim.rs` (191), `recurrence.rs` (151), `source_events.rs` (144), and the reconcile
  half of `property_claims.rs`: they read and write rows. `preflight.rs` (55) is `import_values::check_import_values`.
- Busy and the rungs: `crates/oneiron/src/booking/solver/granted_busy.rs` (177; reads grants) and the grant half of
  `booking/disclosure_rung.rs` (`project_calendar_grant`, the default rungs, the surface ceiling): who may (G36).
- The claim family: the `rmpv` encode and decode of `C/claims/codec.rs`, the predicate table and its descriptors
  (`predicates.rs`; the names are the declaration's), `require_event_subject` (a read).
- COPY: all taken but `persist_imip_blob` (`C/ics/emit.rs`, it writes the vault).

## Outside crates (the old manifest's versions; the old lock file is not in the copy of the old repository)

`icalendar` 0.17, `tz-rs` 0.7.3, `jiff-tzdb` =0.1.8, `chrono` 0.4 (no default features, `std`), `rrule` 0.14. The
lint reads `chrono` as a clock crate (soft finding, as for pack-mail): the pack calls no clock; `rrule` names chrono
too. First check with the four first crates: 8.9 s; first test build with `rrule`: 23.4 s (the machine at load 35).
