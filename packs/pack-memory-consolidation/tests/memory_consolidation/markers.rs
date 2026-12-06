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

    pub fn declaration() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(FACT, TABLE_CLAIM, Shape::Claim)];
        d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
        d.verbs = [STATE, REPLACE, ACCEPT].into_iter().map(|name| VerbDecl::write(name, FORM, FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS])).collect();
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

/// Sentence 5's marker (line 11 of the reading), with two live replacements written by Memory's own moves: the job
/// finds the marker due and writes none (Memory takes a claim labelled Inferred from no writer of the class the Gate
/// proves for a pack's own job: need CORE-WRITES-PACK-ROWS) and tells it as owed; the Owner's manual upkeep opens it,
/// written from both members, and the marker page shows it with its members.
#[test]
fn two_live_replacements_of_one_claim_make_the_job_tell_a_marker_owed_and_the_owners_upkeep_open_it_over_both() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(fixture::declaration(), fixture::Body(fixture::declaration())));
    vault.install(&declaration());
    vault.install(&fixture::declaration());
    let ana = entity(&mut vault, "ana", home());
    let first: Id = vault.owner(fixture::STATE, &ana.0, home());
    let one: Id = vault.owner(fixture::REPLACE, &(ana.0, first, "mate".to_string()), home());
    let two: Id = vault.owner(fixture::REPLACE, &(ana.0, first, "water".to_string()), home());
    let _: () = vault.owner(fixture::ACCEPT, &(ana.0, one), home());
    let _: () = vault.owner(fixture::ACCEPT, &(ana.0, two), home());
    let report = vault.tick_after(HOUR);
    assert_eq!(firings(&report.receipts).len(), 1, "{:?}", report.refused);
    let health: Health = vault.owner(verbs::HEALTH, &(), home());
    assert_eq!((health.markers_owed, health.open_markers, health.upkeep_refused), (1, 0, 0), "the job tells the marker owed: {health:?}");
    let run: UpkeepRun = vault.owner(verbs::UPKEEP, &(), home());
    assert_eq!(run.markers_opened, 1, "the Owner's upkeep opens it: {run:?}");
    let subject = RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, ana.0.to_stored().to_vec());
    let markers: ConflictPage = vault.owner(verbs::CONFLICT_PAGE, &ConflictPageAsked { subject, after: None, limit: 0 }, home());
    let mut members = vec![core_pack_api::rows::memory::claim_key(ana, core_pack_api::rows::memory::ClaimId(one)), core_pack_api::rows::memory::claim_key(ana, core_pack_api::rows::memory::ClaimId(two))];
    members.sort();
    assert_eq!(markers.markers.iter().map(|m| m.members.clone()).collect::<Vec<_>>(), vec![members], "one marker over both members");
    let again: UpkeepRun = vault.owner(verbs::UPKEEP, &(), home());
    assert_eq!(again.markers_opened, 0, "no second marker over the same members");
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
