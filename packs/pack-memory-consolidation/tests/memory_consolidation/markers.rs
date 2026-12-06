//! The doors of the marker over two live replacements and of the open-marker read, with the test's own fixture pack
//! that makes them by Memory's moves.

use super::*;

/// A pack of the test's own, `fixture`, whose claims of its own kind may be replaced twice: a fact is stated, two
/// replacements labelled a tool's output wait as proposed (Memory's `supersede_own_claim`), and a person accepts each
/// (Memory's `accept_claim`). So one claim has two live replacements, written by Memory's own moves.
mod fixture {
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::checkin::classes;
    use core_pack_api::rows::memory::{ClaimId, EntityId, NewClaim, Source, Stake, TABLE_CLAIM, WriteContext, claim_key};
    use core_pack_api::rows::scope::{Window, level};
    use core_pack_api::rows::store::{Batch, KindDecl, Shape, View};
    use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, read_input};

    pub const PACK: Name = Name::new("fixture");
    pub const FACT: Name = Name::new("fixture.fact");
    const FORM: Name = Name::new("fixture.form");
    const ROWS: Name = Name::new("fixture.rows");
    pub const STATE: Name = Name::new("fixture.fact.state");
    pub const REPLACE: Name = Name::new("fixture.fact.replace");
    pub const ACCEPT: Name = Name::new("fixture.fact.accept");
    /// States `count` claims about one subject in one act, each labelled a tool's output, so each waits as proposed.
    pub const STATE_MANY: Name = Name::new("fixture.fact.state_many");

    pub fn declaration() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(FACT, TABLE_CLAIM, Shape::Claim)];
        d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
        d.verbs = [STATE, REPLACE, ACCEPT, STATE_MANY].into_iter().map(|name| VerbDecl::write(name, FORM, FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS])).collect();
        d
    }

    pub struct Body(pub Declaration);

    fn fact(cx: &ActContext, about: Id, value: &str, source: Source, origin: &str) -> NewClaim {
        NewClaim { subject: EntityId(about), predicate: Name::new("fact.drinks"), value: value.into(), holds: Window::ALWAYS, place: cx.place, source, stake: Stake::Ordinary, level: level::PRIVATE, written_from: Vec::new(), origin: origin.as_bytes().to_vec() }
    }

    fn done<T: serde::Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
        Ok(Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() })
    }

    impl CompiledBody for Body {
        fn pin(&self) -> Pin {
            self.0.pin()
        }
        fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
            let decl = self.0.verbs.iter().find(|v| &v.name == name).ok_or_else(|| Refusal::new(Name::new("fixture.no_such_verb"), "no such verb"))?;
            let args = read_input(decl, &cx.place, input)?.args;
            let kind = &self.0.kinds[0];
            let writer = WriteContext { writer: core.memory().writer().expect("a proved writer"), at: cx.at };
            let unreadable = |_| Refusal::new(Name::new("fixture.unreadable"), "the input");
            if name == &STATE {
                let about: Id = postcard::from_bytes(&args).map_err(unreadable)?;
                let (ClaimId(id), batch) = core.memory().state_claim(view, kind, &writer, fact(cx, about, "tea", Source::UserStated, "first"))?;
                done(&id, batch)
            } else if name == &REPLACE {
                let (about, old, value): (Id, Id, String) = postcard::from_bytes(&args).map_err(unreadable)?;
                let origin = format!("replacement/{value}");
                let (ClaimId(id), batch) = core.supersede_own_claim(view, kind, &writer, &claim_key(EntityId(about), ClaimId(old)), fact(cx, about, &value, Source::ToolOutput, &origin))?;
                done(&id, batch)
            } else if name == &STATE_MANY {
                let (about, count): (Id, u32) = postcard::from_bytes(&args).map_err(unreadable)?;
                let mut batch = Batch::new();
                for i in 0..count {
                    let (_, put) = core.memory().state_claim(view, kind, &writer, fact(cx, about, &format!("tea {i}"), Source::ToolOutput, &format!("many/{i}")))?;
                    batch = batch.and(put);
                }
                done(&(), batch)
            } else {
                let (about, id): (Id, Id) = postcard::from_bytes(&args).map_err(unreadable)?;
                done(&(), core.memory().accept_claim(view, kind, &writer, EntityId(about), ClaimId(id))?)
            }
        }
        fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
            Err(Refusal::new(Name::new("fixture.no_such_hook"), format!("{hook}")))
        }
    }
}

/// The vault of the marker doors: this pack and the fixture installed, Ana, her first claim and two replacements of
/// it, each accepted, so the first claim has two live replacements at one place.
fn two_live_replacements() -> (Vault, EntityId, Id, Id, Id) {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(fixture::declaration(), fixture::Body(fixture::declaration())));
    vault.install(&declaration());
    vault.install(&fixture::declaration());
    let ana = entity(&mut vault, "ana", home());
    let first: Id = vault.owner(fixture::STATE, &ana.0, home());
    let one: Id = vault.owner(fixture::REPLACE, &(ana.0, first, "mate".to_string()), home());
    let two: Id = vault.owner(fixture::REPLACE, &(ana.0, first, "water".to_string()), home());
    let _: () = vault.owner(fixture::ACCEPT, &(ana.0, one), home());
    let _: () = vault.owner(fixture::ACCEPT, &(ana.0, two), home());
    (vault, ana, first, one, two)
}

fn markers_of(vault: &mut Vault, ana: EntityId) -> Vec<Vec<RowKey>> {
    let subject = RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, ana.0.to_stored().to_vec());
    let page: ConflictPage = vault.owner(verbs::CONFLICT_PAGE, &ConflictPageAsked { subject, after: None, limit: 0 }, home());
    page.markers.into_iter().map(|m| m.members).collect()
}

fn member(ana: EntityId, id: Id) -> RowKey {
    core_pack_api::rows::memory::claim_key(ana, core_pack_api::rows::memory::ClaimId(id))
}

/// Sentence 5's marker (lines 11 of the second reading and 1 of the third), with two live replacements written by
/// Memory's own moves: the SCHEDULED JOB opens the marker over both at their one place, written as an agent's
/// inference under the job's proved id (the door keeps a body's class unless it claims a person), and owes none; the
/// marker page shows it with its members, and neither the Owner's upkeep nor the next run opens a second.
#[test]
fn the_scheduled_job_opens_the_marker_over_two_live_replacements_of_one_claim_at_one_place_and_owes_none() {
    let (mut vault, ana, _, one, two) = two_live_replacements();
    let report = vault.tick_after(HOUR);
    assert!(!firings(&report.receipts).is_empty() && firings(&report.receipts).iter().all(|r| r.end == ReceiptEnd::Applied), "{:?}", report.refused);
    let health: Health = vault.owner(verbs::HEALTH, &(), home());
    assert_eq!((health.markers_owed, health.open_markers, health.upkeep_refused), (0, 1, 0), "the job opened the marker: {health:?}");
    let mut members = vec![member(ana, one), member(ana, two)];
    members.sort();
    assert_eq!(markers_of(&mut vault, ana), vec![members], "one marker over both members");
    let run: UpkeepRun = vault.owner(verbs::UPKEEP, &(), home());
    assert_eq!(run.markers_opened, 0, "the Owner's upkeep opens no second marker: {run:?}");
    vault.tick_after(HOUR);
    assert_eq!(markers_of(&mut vault, ana).len(), 1, "nor does the next run");
}

/// Line 4 of the third reading: ONE open marker per replaced claim and place. A third live replacement of the same
/// claim at the same place, while the marker over the first two is open, JOINS it: the open marker is replaced by one
/// over all three in the same batch, never a second open marker beside it.
#[test]
fn a_third_live_replacement_at_the_place_of_an_open_marker_joins_it_and_opens_no_second_marker_beside_it() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(fixture::declaration(), fixture::Body(fixture::declaration())));
    vault.install(&declaration());
    vault.install(&fixture::declaration());
    let ana = entity(&mut vault, "ana", home());
    let first: Id = vault.owner(fixture::STATE, &ana.0, home());
    // Three replacements wait while the first claim stands (Memory replaces no claim it has already replaced).
    let [one, two, three]: [Id; 3] = ["mate", "water", "juice"].map(|value| vault.owner(fixture::REPLACE, &(ana.0, first, value.to_string()), home()));
    let _: () = vault.owner(fixture::ACCEPT, &(ana.0, one), home());
    let _: () = vault.owner(fixture::ACCEPT, &(ana.0, two), home());
    let run: UpkeepRun = vault.owner(verbs::UPKEEP, &(), home());
    assert_eq!(run.markers_opened, 1, "{run:?}");
    let _: () = vault.owner(fixture::ACCEPT, &(ana.0, three), home());
    let again: UpkeepRun = vault.owner(verbs::UPKEEP, &(), home());
    vault.tick_after(HOUR);
    let health: Health = vault.owner(verbs::HEALTH, &(), home());
    assert_eq!((again.refused, health.open_markers), (0, 1), "one open marker for one replaced claim at one place: {again:?} {health:?}");
    let mut all = vec![member(ana, one), member(ana, two), member(ana, three)];
    all.sort();
    assert_eq!(markers_of(&mut vault, ana), vec![all], "the open marker holds all three members");
}

/// Line 4 of the third reading, through the SCHEDULED JOB: the marker the Owner's upkeep opened over two live
/// replacements is joined by the job when a third is accepted (the job, writing as an agent, replaces the marker of
/// the pack's own kind): one open marker over all three, none beside it, nothing refused.
#[test]
fn the_scheduled_job_joins_a_third_live_replacement_to_the_marker_the_owners_upkeep_opened() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(fixture::declaration(), fixture::Body(fixture::declaration())));
    vault.install(&declaration());
    vault.install(&fixture::declaration());
    let ana = entity(&mut vault, "ana", home());
    let first: Id = vault.owner(fixture::STATE, &ana.0, home());
    let [one, two, three]: [Id; 3] = ["mate", "water", "juice"].map(|value| vault.owner(fixture::REPLACE, &(ana.0, first, value.to_string()), home()));
    let _: () = vault.owner(fixture::ACCEPT, &(ana.0, one), home());
    let _: () = vault.owner(fixture::ACCEPT, &(ana.0, two), home());
    let run: UpkeepRun = vault.owner(verbs::UPKEEP, &(), home());
    assert_eq!(run.markers_opened, 1, "{run:?}");
    let _: () = vault.owner(fixture::ACCEPT, &(ana.0, three), home());
    let report = vault.tick_after(HOUR);
    assert!(!firings(&report.receipts).is_empty() && firings(&report.receipts).iter().all(|r| r.end == ReceiptEnd::Applied), "{:?}", report.refused);
    let health: Health = vault.owner(verbs::HEALTH, &(), home());
    assert_eq!((health.upkeep_refused, health.open_markers), (0, 1), "{health:?}");
    let mut all = vec![member(ana, one), member(ana, two), member(ana, three)];
    all.sort();
    assert_eq!(markers_of(&mut vault, ana), vec![all], "the job joined the third member to the open marker");
}

/// Line 2 of the third reading (HIGH): a run that reads a full run's claims, the last of them still proposed (Memory
/// names no proposed claim as a source, so the cursor cannot be written from it), keeps its place: the next run
/// reaches the claims after it and the pass ends; it never reads the same window for ever.
#[test]
fn a_full_run_whose_last_claim_is_still_proposed_keeps_its_place_and_the_next_run_reaches_the_later_claims() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(fixture::declaration(), fixture::Body(fixture::declaration())));
    vault.install(&declaration());
    vault.install(&fixture::declaration());
    let ana = entity(&mut vault, "ana", home());
    let _: () = vault.owner(fixture::STATE_MANY, &(ana.0, pack_memory_consolidation::body::CLAIMS_PER_RUN_AT_MOST as u32 + 1), home());
    let cursor = |vault: &mut Vault| -> CursorRow { stored::<CursorRow>(vault, &kinds::TABLE_CURSOR).into_iter().next().expect("the job's cursor").1 };
    let mut runs = Vec::new();
    for _ in 0..3 {
        let report = vault.tick_after(HOUR);
        assert!(firings(&report.receipts).iter().all(|r| r.end == ReceiptEnd::Applied), "{:?}", report.refused);
        runs.push(cursor(&mut vault));
        if runs.last().is_some_and(|c| c.pass_began.is_none()) {
            break;
        }
    }
    assert!(
        runs.iter().any(|c| c.after.is_some() && c.refused >= 1 && c.refused_word.as_deref() == Some("memory.source_not_approved")),
        "a run that stopped on the proposed claim kept its place and counted the refusal: {runs:?}"
    );
    let last = runs.last().expect("a run");
    assert_eq!((last.pass_began, last.after.clone()), (None, None), "the pass ended: {runs:?}");
    assert!(last.claims < pack_memory_consolidation::body::CLAIMS_PER_RUN_AT_MOST as u32, "the last run read the later claims, not the same full window: {runs:?}");
}

/// PORT line 23 of the reading (old `settle/preference_pair.rs` lines 88 to 94, FIX 3079): a marker is open only
/// while two of its members still stand (believed, not refused, still holding). Once a member is replaced, the
/// page answers no marker and the count holds none open; the marker row itself stays as it was.
#[test]
fn a_marker_one_of_whose_two_members_is_replaced_is_no_longer_open_on_the_page_or_in_the_count() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(fixture::declaration(), fixture::Body(fixture::declaration())));
    vault.install(&declaration());
    vault.install(&fixture::declaration());
    let ana = entity(&mut vault, "ana", home());
    let first: Id = vault.owner(fixture::STATE, &ana.0, home());
    let one: Id = vault.owner(fixture::REPLACE, &(ana.0, first, "mate".to_string()), home());
    let two: Id = vault.owner(fixture::REPLACE, &(ana.0, first, "water".to_string()), home());
    let _: () = vault.owner(fixture::ACCEPT, &(ana.0, one), home());
    let _: () = vault.owner(fixture::ACCEPT, &(ana.0, two), home());
    let run: UpkeepRun = vault.owner(verbs::UPKEEP, &(), home());
    assert_eq!(run.markers_opened, 1, "{run:?}");
    let subject = RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, ana.0.to_stored().to_vec());
    let page = |vault: &mut Vault| -> ConflictPage { vault.owner(verbs::CONFLICT_PAGE, &ConflictPageAsked { subject: subject.clone(), after: None, limit: 0 }, home()) };
    assert_eq!(page(&mut vault).markers.len(), 1);
    let three: Id = vault.owner(fixture::REPLACE, &(ana.0, one, "tea".to_string()), home());
    let _: () = vault.owner(fixture::ACCEPT, &(ana.0, three), home());
    let replaced = vault.stored_rows().into_iter().find(|(k, _)| *k == core_pack_api::rows::memory::claim_key(ana, core_pack_api::rows::memory::ClaimId(one))).and_then(|(_, row)| row.read::<ClaimBody>()).expect("stored");
    assert_eq!(replaced.belief, BeliefState::Replaced, "the member no longer stands");
    vault.reopen();
    assert!(page(&mut vault).markers.is_empty(), "a marker with one standing member is not open");
    let health: Health = vault.owner(verbs::HEALTH, &(), home());
    assert_eq!(health.open_markers, 0, "{health:?}");
}
