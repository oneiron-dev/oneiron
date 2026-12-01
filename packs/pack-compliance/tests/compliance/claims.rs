//! The four claim verbs in a vault, on a person's entity of Memory (gate sentences 7 and 8). The core's contact
//! (G87) is not built, so the person is an entity of the smallest kind a test can declare, put by the Owner with
//! Memory's own verb.

use crate::vault::{Compliance, elsewhere, home};
use core_gate::core_body::part_a::memory::{PUT_ENTITY, PutEntityInput, READ_ROW, SeenRow};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{BeliefState, ClaimBody, ClaimId, EntityId, Source, TABLE_CLAIM, TABLE_ENTITY, claim_key};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, Version};
use core_secret::KeyHandle;
use pack_compliance::forms::{BasisArgs, BasisFacts, BasisValue, Claimed, MarkArgs, PlaceArgs, PlaceValue, UnmarkArgs};
use pack_compliance::{body, declaration, verbs, words};
use proofs_host::{Build, Vault, decode, done, refused};
use serde::Serialize;

const STAND_IN: Name = Name::new("standin");
const KIND_PERSON: Name = Name::new("standin.person");

/// A pack that declares one kind of entity and no verb: the person a claim is about.
fn stand_in_declaration() -> Declaration {
    let mut d = Declaration::new(STAND_IN, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(KIND_PERSON, TABLE_ENTITY, Shape::Entity { document: None })];
    d
}

struct NoVerbs;

impl CompiledBody for NoVerbs {
    fn pin(&self) -> Pin {
        stand_in_declaration().pin()
    }
    fn call(&self, name: &Name, _: &ActContext, _: &dyn View, _: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(Name::new("standin.no_entry"), format!("no entry {name}")))
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Continue])
    }
}

fn installed_with_a_kind_of_person() -> Compliance {
    let build = Build::default().with_pack(pack_mail::declaration(), pack_mail::body()).with_pack(declaration(), body()).with_pack(stand_in_declaration(), NoVerbs);
    let mut vault = Vault::open(build);
    vault.install(&declaration());
    vault.install(&stand_in_declaration());
    Compliance { vault }
}

/// A call of one of Memory's own verbs, which read their place from the input's frame.
fn memory_call<T: Serialize>(c: &mut Compliance, who: Option<&KeyHandle>, verb: Name, args: &T, place: Place) -> CallAnswer {
    let frame = ActInput { place: Some(place), args: postcard::to_allocvec(args).unwrap(), ..ActInput::default() };
    match who {
        None => c.vault.owner_frame(verb, frame, place),
        Some(key) => c.vault.call(Some(key.clone()), verb, frame, place),
    }
}

/// The Owner puts an entity with Memory's own verb: its key and its id.
fn an_entity(c: &mut Compliance, origin: &[u8]) -> (RowKey, EntityId) {
    let new = PutEntityInput { kind: KIND_PERSON, origin: origin.to_vec(), label: "a stand-in person".into(), fields: Default::default(), level: level::PRIVATE, written_from: Vec::new() };
    let key: RowKey = decode(&done(memory_call(c, None, PUT_ENTITY, &new, home()), &PUT_ENTITY).0);
    let id = EntityId(Id::from_stored(&key.key).expect("an entity's key is its id"));
    (key, id)
}

fn claimed<T: Serialize>(c: &mut Compliance, verb: Name, args: &T) -> ClaimId {
    decode::<Claimed>(&done(c.call(None, verb.clone(), args, home()), &verb).0).claim
}

/// A claim as `who` reads it at `at` with Memory's own read; `None` when the read is refused or shows no row.
fn read_claim(c: &mut Compliance, who: Option<&KeyHandle>, key: &RowKey, at: Place) -> Option<ClaimBody> {
    match c.call(who, READ_ROW, key, at) {
        CallAnswer::Refused { .. } => None,
        other => decode::<Option<SeenRow>>(&done(other, &READ_ROW).0).and_then(|seen| seen.row.read::<ClaimBody>()),
    }
}

#[test]
fn a_reader_with_no_power_at_a_persons_place_reads_no_governed_basis_or_place_claim_and_an_erase_of_the_person_or_of_the_evidence_takes_the_claims() {
    let mut c = installed_with_a_kind_of_person();
    let (person_key, person) = an_entity(&mut c, b"person 7f3a");
    let (evidence_key, evidence) = an_entity(&mut c, b"evidence 7f3a");
    // The three claims, each once: a repeat with the same value states nothing new.
    let mark = MarkArgs { subject: person, worked_by: "stand-in-crm-7f3a".into() };
    let governed = claimed(&mut c, verbs::GOVERNED_MARK, &mark);
    assert_eq!(claimed(&mut c, verbs::GOVERNED_MARK, &mark), governed, "the same mark again writes nothing");
    let facts = BasisFacts { recorded: true, explicit_opt_in: true, ..BasisFacts::default() };
    let first = BasisValue { channel: "email".into(), facts, legal_form: Some("stand-in-form-7f3a".into()), ..BasisValue::default() };
    let basis_args = |basis: &BasisValue| BasisArgs { subject: person, basis: basis.clone(), evidence: vec![evidence_key.clone()] };
    let basis_first = claimed(&mut c, verbs::BASIS_PUT, &basis_args(&first));
    assert_eq!(claimed(&mut c, verbs::BASIS_PUT, &basis_args(&first)), basis_first, "the same basis again writes nothing");
    let observed = claimed(&mut c, verbs::PLACE_OBSERVE, &PlaceArgs { subject: person, observed: PlaceValue { place: "EU/DE".into(), per_mille: 900 } });
    // A changed basis for the channel: the standing claim is withdrawn and the new one stands alone.
    let mut second = first.clone();
    second.facts.no_objection = true;
    let basis = claimed(&mut c, verbs::BASIS_PUT, &basis_args(&second));
    let key = |claim: ClaimId| claim_key(person, claim);
    let belief = |c: &mut Compliance, claim: ClaimId| read_claim(c, None, &key(claim), home()).map(|body| body.belief);
    assert_ne!(basis, basis_first);
    assert_eq!((belief(&mut c, basis_first), belief(&mut c, basis)), (Some(BeliefState::Withdrawn), Some(BeliefState::Believed)));
    assert_eq!(read_claim(&mut c, None, &key(governed), home()).map(|body| body.source), Some(Source::UserStated), "a person's own mark is a person's statement");
    // Sentence 7: a second reader, a member of another place, reads none of the three; the Owner reads each.
    let reader = c.vault.let_in("a reader of another place", Some(elsewhere())).key;
    for claim in [governed, basis, observed] {
        assert!(belief(&mut c, claim).is_some(), "the Owner reads the claim at the person's place");
        for at in [home(), elsewhere()] {
            assert_eq!(read_claim(&mut c, Some(&reader), &key(claim), at), None, "a reader with no power at the person's place reads no claim");
        }
    }
    // Unmark withdraws a governed claim on the person named, and nothing else.
    let unmark = |c: &mut Compliance, subject: EntityId, claim: ClaimId| c.call(None, verbs::GOVERNED_UNMARK, &UnmarkArgs { subject, claim }, home());
    assert_eq!(refused(unmark(&mut c, person, basis)).word, words::NO_SUCH_CLAIM, "a basis claim is no governed claim");
    assert_eq!(refused(unmark(&mut c, evidence, governed)).word, words::NO_SUCH_CLAIM, "the claim is on another entity");
    assert_eq!(belief(&mut c, basis), Some(BeliefState::Believed), "the refused unmark withdrew nothing");
    // Two packs that work one person hold two marks: the second mark leaves the first standing, and when the
    // second pack unmarks, the person is still governed by the first pack's mark.
    let other = claimed(&mut c, verbs::GOVERNED_MARK, &MarkArgs { subject: person, worked_by: "stand-in-desk-9c1d".into() });
    assert_eq!((belief(&mut c, governed), belief(&mut c, other)), (Some(BeliefState::Believed), Some(BeliefState::Believed)), "one standing mark per person and worker");
    done(unmark(&mut c, person, other), &verbs::GOVERNED_UNMARK);
    assert_eq!((belief(&mut c, governed), belief(&mut c, other)), (Some(BeliefState::Believed), Some(BeliefState::Withdrawn)), "the first worker's mark stands");
    // A member's own mark and unmark: the withdraw is Memory's move inside the member's act, under the power of
    // the pack's verb alone (the member's role gives no power of Memory's by name).
    let member = c.vault.let_in("a member", Some(home())).key;
    let by_member = MarkArgs { subject: person, worked_by: "stand-in-member-3d5e".into() };
    let theirs = decode::<Claimed>(&done(c.call(Some(&member), verbs::GOVERNED_MARK, &by_member, home()), &verbs::GOVERNED_MARK).0).claim;
    // A second member cannot unmark a person another writer marked: who calls is the Gate's proved writer, and the
    // mark answers as not there. An Owner's unmark of another writer's mark is refused the same way today (a body
    // is not told that its caller is an Owner: need COMP-CC4).
    let second = c.vault.let_in("a second member", Some(home())).key;
    for (caller, claim) in [(Some(&second), theirs), (Some(&second), governed), (None, theirs)] {
        assert_eq!(refused(c.call(caller, verbs::GOVERNED_UNMARK, &UnmarkArgs { subject: person, claim }, home())).word, words::NO_SUCH_CLAIM, "not the mark's writer");
    }
    assert_eq!((belief(&mut c, theirs), belief(&mut c, governed)), (Some(BeliefState::Believed), Some(BeliefState::Believed)), "both marks stand");
    done(c.call(Some(&member), verbs::GOVERNED_UNMARK, &UnmarkArgs { subject: person, claim: theirs }, home()), &verbs::GOVERNED_UNMARK);
    assert_eq!((belief(&mut c, theirs), belief(&mut c, governed)), (Some(BeliefState::Withdrawn), Some(BeliefState::Believed)), "the member's mark is withdrawn, the first worker's stands");
    done(unmark(&mut c, person, governed), &verbs::GOVERNED_UNMARK);
    assert_eq!(belief(&mut c, governed), Some(BeliefState::Withdrawn));
    assert_eq!(refused(unmark(&mut c, person, governed)).word, words::NO_SUCH_CLAIM, "a withdrawn claim does not stand");
    let marked_again = claimed(&mut c, verbs::GOVERNED_MARK, &mark);
    // Sentence 8: an erase of the evidence row takes the basis that rests on it; the other claims stand.
    c.vault.erase(&evidence_key, home());
    assert_eq!((belief(&mut c, basis), belief(&mut c, basis_first)), (None, None), "the basis went with its evidence");
    assert!(belief(&mut c, marked_again).is_some() && belief(&mut c, observed).is_some());
    // An erase of the person takes every claim about it, at the tick that lands the erase: tick by tick, at no
    // tick is the person gone while a claim about it is stored. And no stored row keeps a claim's words.
    let prefix = person.0.to_stored();
    c.vault.erase_confirmed(&person_key, home());
    let mut landed = false;
    for _ in 0..8 {
        c.vault.ticks(1);
        let rows = c.vault.stored_rows();
        c.vault.reopen();
        let person_stands = rows.iter().any(|(key, _)| key == &person_key);
        let claims = rows.iter().filter(|(key, _)| key.table == TABLE_CLAIM && key.key.starts_with(&prefix)).count();
        assert!(person_stands || claims == 0, "the claims are gone at the tick that lands the erase of the person, not after it");
        landed = !person_stands;
        if landed {
            break;
        }
    }
    assert!(landed, "the erase landed within eight ticks");
    let left = c.vault.stored_rows().iter().filter(|(key, _)| key.table == TABLE_CLAIM && key.key.starts_with(&prefix)).count();
    c.vault.reopen();
    assert_eq!(left, 0, "no claim about the erased person is stored");
    for words in [&b"stand-in-crm-7f3a"[..], b"stand-in-form-7f3a"] {
        assert_eq!(c.vault.tables_holding(words), Vec::<String>::new(), "no stored row keeps a claim's words");
        c.vault.reopen();
    }
}
