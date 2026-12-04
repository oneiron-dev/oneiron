//! Sentence 5, the level and the source of a turn, AS FAR AS THIS PACK PROVES IT: a turn that Memory gives to
//! fewer readers than the thread's place has is not sent to the thread's contacts. The Gate's own judgment of the
//! audience a send reaches is not built (request CHAN-R4); until it stands the send fails closed.
//!
//! The turns here are written by a test pack: the notes pack writes one level and names no source.

use super::platform::{Service, Taken, table_taken};
use super::*;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, NewRecord, Source, TABLE_RECORD, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{KindDecl, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, RolePreset, Undo, VerbDecl, Version};
use proofs_host::{decode, done, refused};
use serde::Deserialize;

const PUT: Name = Name::new("turn-writer.put");
const ARCHIVE: Name = Name::new("turn-writer.archive");
const EFFECT: Name = Name::new("turn-writer.turn_rows");
const FORM: Name = Name::new("turn-writer.form.turn");

/// What the test pack's verb `put` takes: the level of the record and the rows its words came from. It answers
/// the record's key; `archive` takes that key.
#[derive(Serialize, Deserialize)]
struct PutTurn {
    level: u8,
    written_from: Vec<RowKey>,
}

/// A pack that writes a record of Memory's with [`WORDS`] at the call's place, by its caller.
struct TurnWriter(Declaration);

fn turn_writer() -> (Declaration, TurnWriter) {
    let mut d = Declaration::new(Name::new("turn-writer"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl { erased_with: vec![KIND_LINEAGE, KIND_ARCHIVE_MARK], ..KindDecl::new(Name::new("turn-writer.turn"), TABLE_RECORD, Shape::Record) }];
    d.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    d.verbs = vec![VerbDecl::write(PUT, FORM, FORM, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: ARCHIVE }, &[EFFECT]), VerbDecl::write(ARCHIVE, FORM, FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT])];
    // A member of a place may write a turn there.
    d.words.role_presets = vec![RolePreset { role: core_pack_api::decls::grant::roles::MEMBER, powers: vec![PUT] }];
    (d.clone(), TurnWriter(d))
}

impl CompiledBody for TurnWriter {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let args = decode::<ActInput>(input).args;
        let by = WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Human }), at: cx.at };
        if name == &ARCHIVE {
            return Ok(Answer { batch: core.memory().archive(view, &by, &decode(&args))?, ..Answer::default() });
        }
        let PutTurn { level, written_from } = decode(&args);
        let new = NewRecord { place: cx.place, text: WORDS.to_string(), fields: Default::default(), source: Source::UserStated, level, written_from, origin: cx.act.to_stored().to_vec() };
        let (id, batch) = core.memory().put_record(view, &self.0.kinds[0], &by, new)?;
        Ok(Answer { output: postcard::to_allocvec(&record_key(id)).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A rooted vault with the channels pack, one platform that answers, the stand-in of `identity.select`, the notes
/// pack and the turn writer; and a thread bound at [`home`].
fn vault_and_thread() -> (Vault, RowKey) {
    let (selector, selecting) = identity::selector(&["test-platform"], identity());
    let ((platform, service), (writer, writing)) = (platform("test-platform", Service::Answers), turn_writer());
    let build = Build::default().with_pack(pack_channels::declaration(), pack_channels::body()).with_pack(proofs_test_client::declaration(), proofs_test_client::body());
    let mut vault = Vault::open(build.with_pack(selector.clone(), selecting).with_pack(platform.clone(), service).with_pack(writer.clone(), writing));
    for declaration in [selector, pack_channels::declaration(), proofs_test_client::declaration(), platform, writer] {
        vault.install(&declaration);
    }
    let thread = a_thread(&mut vault, "test-platform", "chat-42", home());
    (vault, thread)
}

/// The requests the platform took and the delivery rows that stand.
fn left(vault: &mut Vault) -> (usize, usize) {
    (vault.rows_of::<Taken>(&table_taken("test-platform")).len(), deliveries(vault).len())
}

/// The Owner's send of `turn` into `thread` is refused with `channels.narrower_turn`, and the sentence names the
/// request it waits for.
fn refused_as_narrower(vault: &mut Vault, thread: &RowKey, turn: &RowKey, what: &str) {
    let refusal = refused(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", thread, turn), home()), home()));
    assert_eq!(refusal.word, pack_channels::words::NARROWER_TURN, "{what}: {refusal}");
    assert!(refusal.to_string().contains("CHAN-R4"), "the sentence names what it waits for: {refusal}");
}

/// A member's SEALED turn kept at the thread's own place is given to her and to the Owner, not to the place; a
/// RESTRICTED one to fewer than the place. The Owner, who reads both, cannot send either to the thread's contacts:
/// the send is refused before the platform is asked anything, and no delivery is written. The same member's turn
/// at the level a row with no stamp has goes.
#[test]
fn a_members_sealed_or_restricted_turn_at_the_threads_place_is_refused_before_any_fill_and_her_plain_turn_goes() {
    let (mut vault, thread) = vault_and_thread();
    let member = vault.let_in("a member", Some(home()));
    let hers = |vault: &mut Vault, level: u8| -> RowKey { decode(&done(vault.call_as(&member.key, PUT, &PutTurn { level, written_from: Vec::new() }, home()), &PUT).0) };
    let (sealed, restricted, plain) = (hers(&mut vault, level::SEALED), hers(&mut vault, level::RESTRICTED), hers(&mut vault, level::UNSTAMPED));
    refused_as_narrower(&mut vault, &thread, &sealed, "a sealed turn");
    refused_as_narrower(&mut vault, &thread, &restricted, "a restricted turn");
    assert_eq!(left(&mut vault), (0, 0), "nothing reached the platform and no delivery was written");
    vault.reopen();
    done(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &plain), home()), home()), &verbs::SEND);
    assert_eq!(left(&mut vault), (1, 1), "her turn at the plain level went");
}

/// A turn kept at the thread's own place at a plain level, but WRITTEN FROM a note at a person's own place (a
/// narrower place inside the thread's): Memory gives it to the readers of that note. It is refused before the
/// platform is asked anything. A turn written from a turn of the thread's own place at a plain level goes.
#[test]
fn a_turn_written_from_a_note_at_a_persons_own_place_is_refused_and_one_written_from_a_turn_of_the_threads_place_goes() {
    let (mut vault, thread) = vault_and_thread();
    let (own_note, shared) = (a_turn(&mut vault, room(b"a person's own place")), a_turn(&mut vault, home()));
    let from = |vault: &mut Vault, source: &RowKey| -> RowKey { vault.owner(PUT, &PutTurn { level: level::PRIVATE, written_from: vec![source.clone()] }, home()) };
    let (from_own_note, from_shared) = (from(&mut vault, &own_note), from(&mut vault, &shared));
    refused_as_narrower(&mut vault, &thread, &from_own_note, "a turn written from a person's own note");
    assert_eq!(left(&mut vault), (0, 0), "nothing reached the platform and no delivery was written");
    vault.reopen();
    done(vault.owner_frame(verbs::SEND, frame_at(&send_args("send", &thread, &from_shared), home()), home()), &verbs::SEND);
    assert_eq!(left(&mut vault), (1, 1), "the turn written from a turn of the thread's own place went");
}
