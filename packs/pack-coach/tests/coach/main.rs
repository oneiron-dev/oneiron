//! The Coach pack in a real, rooted vault through the base host and the real Gate (`proofs-host`): the pack is
//! compiled into the build with no body (`Build::with_declaration`) and installed by the Owner with the core's own
//! verb. One test per sentence of the gate, or per key part of one, that can pass on the core as it is (the brief's
//! section 6), named as the sentence; the sentences that wait are NOT PASSED in `NOTES.md` with their needs, and have
//! no test here. No agent is made by hand and no Grant is given to an agent: there is no Coach in the vault yet (G30).
//! A note is written by the OWNER through the core's Memory verbs, as the Coach's definition says the Coach writes it
//! (the halves of 6.7 and 6.8 that pass on the core as it is; the Coach as the writer waits: CORE-WRITES-PACK-ROWS).

mod job_calls;

use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput, PUT_ENTITY, PutEntityInput, READ_DOCUMENT, READ_ROW, STATE_CLAIM, SeenRow, StateClaimInput};
use core_grant::Reach;
use core_memory::shapes::TABLE_DOCUMENT;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::people::PersonId;
use core_pack_api::decls::schedule::{Late, LapseAfter, Trigger};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, Source, Stake};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{Declaration};
use pack_coach::declaration::{jobs_waiting_for_g30};
use pack_coach::{JOBS, declaration, fields, jobs, kinds, verbs};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::Serialize;

const DAY_MS: u64 = 86_400_000;

/// The pack compiled into the build with no body and installed by the Owner: nothing by hand.
fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_declaration(declaration()));
    let install = vault.install(&declaration());
    assert!(install.refused.is_empty(), "the install refused nothing: {:?}", install.refused);
    vault
}

fn name(value: &'static str) -> Value {
    Value::Name(Name::new(value))
}

fn every(period_ms: u64) -> Value {
    Trigger::Every { period_ms, first: None }.to_value()
}

/// THE JOBS AS THEY WILL SHIP, waiting for G30, DREAM-WAKE-CAUSE and DREAM-JOB-WAKE-FORM (not a sentence passed): each of the eight in
/// J4's form, under `dispatch.wake`'s own power and NOT paid (the verb spends nothing), switched by its own Bool key
/// (four ship off), `coach.tune` lapsing after ONE PERIOD OF ITS CADENCE (no longer a fixed day), its call naming the
/// agent the pack brings. The install's rule holds the call to that agent: without it, `pack.job_call`.
#[test]
fn the_coachs_jobs_wait_for_g30_in_j4s_form_and_their_call_names_the_agent_the_pack_brings() {
    let waiting = jobs_waiting_for_g30(declaration());
    assert_eq!(waiting.jobs.len(), 8);
    assert!(waiting.jobs.iter().all(|j| j.power == Some(verbs::DISPATCH_WAKE) && !j.paid && j.verb_called() == &verbs::DISPATCH_WAKE), "every job calls dispatch.wake under its power, unpaid");
    for (job, decl) in JOBS.iter().zip(&waiting.jobs) {
        let lapse = if job.name == jobs::TUNE { Late::Lapse(LapseAfter::Cadence) } else { Late::Run };
        assert_eq!((&decl.late, decl.switch.as_ref()), (&lapse, Some(&job.on)), "{}: its lapse and its switch", job.name);
        let switch = waiting.keys.iter().find(|k| k.name == job.on).expect("each job's switch is declared with it");
        let off = [jobs::AUDITS, jobs::DISTILL, jobs::JUDGMENTS, jobs::TUNE].contains(&job.name);
        assert_eq!(switch.default, Value::Bool(!off), "{} ships {}", job.on, if off { "off" } else { "on" });
    }
    assert_eq!(core_pack::validate(&waiting), Ok(()));
    let without_the_agent = Declaration { agents: Vec::new(), ..waiting };
    assert_eq!(core_pack::validate(&without_the_agent).map_err(|r| r.word), Err(core_pack::words::JOB_CALL), "a call names only an agent the pack brings");
}

// ---------------------------------------------------------------------------------------------
// A note written as the Coach owes it, by the Owner through the core's Memory verbs (6.7 and 6.8, their halves)
// ---------------------------------------------------------------------------------------------

/// A place of the vault's for content rows.
fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("coach.tests"), &[b"home"]))
}

/// Another place of the vault's, which a member given a reach at `home` does not reach.
fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("coach.tests"), &[b"elsewhere"]))
}

/// One of Memory's own verbs, called by the Owner at `place` (the verb reads its place from the input).
fn owner_memory<T: Serialize, O: serde::de::DeserializeOwned>(vault: &mut Vault, place: Place, verb: Name, args: &T) -> O {
    let input = ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() };
    decode(&done(vault.owner_frame(verb.clone(), input, place), &verb).0)
}

/// The Owner states one claim about `about` at `place` with the core's own verb: a row a note is written from (as a
/// wake's note cites the rows its lines speak of). Its id is made from `origin`.
fn owner_states_claim(vault: &mut Vault, about: PersonId, origin: &[u8], place: Place) -> RowKey {
    let claim = StateClaimInput {
        kind: Name::new("memory.claim"),
        subject: EntityId(about.0),
        predicate: Name::new("coach.tests_noted"),
        value: "a row a wake read".into(),
        holds: Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: origin.to_vec(),
    };
    owner_memory(vault, place, STATE_CLAIM, &claim)
}

/// A `coach.note` as the definition says a wake writes it: its six fields with `memory.put_entity`, then its plain
/// lines as its document with `memory.edit_document` (a DERIVED text), both citing `sources` in `written_from`. The
/// run's id is `run` (hex); the one line holds `line`.
fn owner_writes_note(vault: &mut Vault, place: Place, origin: &[u8], (run, line): (&str, &str), sources: Vec<RowKey>) -> (RowKey, EntityId) {
    let fields = [
        (fields::JOB, "coach.issues"),
        (fields::OCCURRENCE, "1700000000000"),
        (fields::RECIPE, pack_coach::files::ISSUES),
        (fields::RECIPE_HASH, "00"),
        (fields::RUN, run),
        (fields::END, fields::ends::WRAPPED),
    ];
    let put = PutEntityInput {
        kind: kinds::NOTE,
        origin: origin.to_vec(),
        label: "a wake of the Coach".into(),
        fields: fields.into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        level: level::PRIVATE,
        written_from: sources.clone(),
    };
    let note: RowKey = owner_memory(vault, place, PUT_ENTITY, &put);
    let entity = EntityId(Id::from_stored(&note.key).expect("an entity's key is its id"));
    let edit = EditDocumentInput { entity, offset: 0, remove: 0, insert: format!("{line}: filed one finding, receipt cited"), source: Source::Inferred, written_from: sources };
    let edited: RowKey = owner_memory(vault, place, EDIT_DOCUMENT, &edit);
    assert_eq!(edited, note, "the lines are the same note's document");
    (note, entity)
}

/// What a member, signed by their own device, is shown of a row at `home` through Memory's own read, and of its
/// document.
fn member_sees(vault: &mut Vault, member: &LetIn, (note, entity): &(RowKey, EntityId), at: Place) -> (Option<SeenRow>, Option<String>) {
    let row = decode(&done(vault.call_signed(&member.key, READ_ROW, note, at), &READ_ROW).0);
    let document = decode(&done(vault.call_signed(&member.key, READ_DOCUMENT, entity, at), &READ_DOCUMENT).0);
    (row, document)
}

fn owner_sees(vault: &mut Vault, (note, entity): &(RowKey, EntityId)) -> (Option<SeenRow>, Option<String>) {
    (vault.owner(READ_ROW, note, home()), vault.owner(READ_DOCUMENT, entity, home()))
}

/// The tables whose stored rows hold `bytes` (the scan of every stored row; the vault is opened again after it).
fn tables_holding(vault: &mut Vault, bytes: &str) -> Vec<String> {
    let tables = vault.tables_holding(bytes.as_bytes());
    vault.reopen();
    tables
}

/// 6.7, THE HALF THAT PASSES ON THE CORE AS IT IS (the writer is the Owner; "the Coach is the writer" and "the Coach
/// reads nothing in a member's private vault" wait: CORE-WRITES-PACK-ROWS, G30): a note names in `written_from` the
/// rows it speaks of. Two notes at one place, one citing a row at that place, the other also a row at another place;
/// both are stored (the scan finds their lines). One member, tried at that place twice: WITHOUT the power to read he
/// is refused (`grant.missing_power`); WITH `memory.read` there he reads the note whose every source he is shown, and
/// NO note, nor its lines, one of whose sources the read at that place does not show (the Owner neither: a read shows
/// what its place shows).
#[test]
fn a_reader_who_is_not_shown_one_of_a_notes_sources_reads_no_note() {
    let mut vault = vault();
    let (about, reader) = (vault.let_in("a person", None), vault.let_in("a reader", None));
    let shown = owner_states_claim(&mut vault, about.person, b"claim/shown", home());
    let hidden = owner_states_claim(&mut vault, about.person, b"claim/hidden", elsewhere());
    let open = owner_writes_note(&mut vault, home(), b"note/every-source-shown", ("0a0b0c0d", "wren-line"), vec![shown.clone()]);
    let narrowed = owner_writes_note(&mut vault, home(), b"note/one-source-elsewhere", ("0e0f1011", "finch-line"), vec![shown, hidden]);
    for line in ["wren-line", "finch-line"] {
        let tables = tables_holding(&mut vault, line);
        assert!(tables.iter().any(|t| t.starts_with(&format!("{TABLE_DOCUMENT} "))), "{line} is stored: the look is not blind: {tables:?}");
    }

    let refusal = refused(vault.call_signed(&reader.key, READ_ROW, &narrowed.0, home()));
    assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "without the power, no read at all");

    vault.give(Holder::person(reader.person), None, &[powers::READ], Reach::At(home()));
    let (row, document) = member_sees(&mut vault, &reader, &open, home());
    assert!(row.is_some() && document.is_some_and(|d| d.contains("wren-line")), "every source shown: he reads the note and its lines");
    let (row, document) = member_sees(&mut vault, &reader, &narrowed, home());
    assert!(row.is_none() && document.is_none(), "one source not shown: he reads no note and no line");
    let (row, document) = owner_sees(&mut vault, &narrowed);
    assert!(row.is_none() && document.is_none(), "nor the Owner, by a read at the place that does not show the source");
    assert!(owner_sees(&mut vault, &open).0.is_some(), "the Owner reads the note whose source the place shows");
}
