//! A keeper beside the import pack, writing the four conversation forms through the Gate.

use crate::fixtures::{attach, elsewhere, home, installed_with, run};
use crate::models::session_log;
use core_gate::core_body::part_a::memory::{READ_ROW, SeenRow};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::conversation::*;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Draft, Expected, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, PlaceFrom, Undo, VerbDecl, Version,
};
use pack_source_import::forms::{Adapter, BatchNamed, Format, OkfAsked, OkfWritten, Undone};
use pack_source_import::{verbs, words};
use proofs_host::{Vault, done, refused};
use std::io::{Cursor, Read};

const INGEST: Name = Name::new("talk.session.ingest");
const ROWS: Name = Name::new("talk.rows");
const QUESTION: &str = "When is high water?";
const REPLY: &str = "High water at six.";

struct Keeper(Pin);

fn with_keeper() -> Vault {
    let mut d = Declaration::new(Name::new("talk"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_filled.push(PORT_CONVERSATION_KEEPER);
    d.effects.push(EffectDecl {
        name: ROWS,
        guarded: false,
    });
    d.verbs.push(VerbDecl {
        place: PlaceFrom::Input,
        ..VerbDecl::write(
            INGEST,
            Name::new("talk.form.ingest_session"),
            Name::new("talk.form.ingested"),
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[ROWS],
        )
    });
    let keeper = Keeper(d.pin());
    installed_with(d, keeper)
}

fn ids() -> (ConversationId, SessionId, TurnId, MessageId) {
    (
        ConversationId::of(&[b"harbour"]),
        SessionId::of(&[b"s-1"]),
        TurnId::of(&[b"question"]),
        MessageId::of(&[b"reply"]),
    )
}

impl CompiledBody for Keeper {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        assert_eq!(name, &INGEST);
        let (conversation, session, turn, message) = ids();
        let at = cx.at;
        let level = level::PRIVATE;
        let thread = ConversationBody {
            person: cx.actor.id,
            at,
            level,
            within: None,
            kept: vec![],
        };
        let opened = SessionBody {
            conversation,
            at,
            anchor: None,
            seated: None,
            level,
            kept: b"keeper-only".to_vec(),
        };
        let first = TurnBody {
            conversation,
            session,
            author: cx.actor.id,
            at,
            follows: None,
            thread: None,
            text: QUESTION.into(),
            level,
            kept: vec![],
        };
        let later = MessageBody {
            conversation,
            turn,
            order: 0,
            text: REPLY.into(),
            level,
            kept: vec![],
        };
        let root = conversation_key(conversation);
        let start = session_key(conversation, session);
        let question = turn_key(conversation, turn);
        let reply = message_key(conversation, turn, message);
        let mut batch = Batch::new();
        for row in [
            Draft::in_form(root, TABLE_CONVERSATION, cx.place, &thread),
            Draft::in_form(start, TABLE_SESSION, cx.place, &opened),
            Draft::in_form(question, TABLE_TURN, cx.place, &first),
            Draft::in_form(reply, TABLE_MESSAGE, cx.place, &later),
        ] {
            let draft = row.unwrap();
            batch = batch.expect(draft.key.clone(), Expected::Absent).put(draft);
        }
        // TalkIngested on the wire: session, added, conversation, associations.
        let associations = Vec::<(String, Id, Id)>::new();
        let ingested = (session.0, 2u64, conversation.0, associations);
        Ok(Answer {
            batch,
            output: postcard::to_allocvec(&ingested).unwrap(),
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![])
    }
}

#[test]
fn okf_write_exports_g50_sessions_turns_and_messages() {
    let mut vault = with_keeper();
    let frame = ActInput {
        place: Some(home()),
        ..ActInput::default()
    };
    done(vault.owner_frame(INGEST, frame, home()), &INGEST);
    let (conversation, session, turn, message) = ids();
    let written: OkfWritten = vault.owner(verbs::OKF_WRITE, &OkfAsked {}, home());
    assert_eq!(written.concepts, 3);
    let mut zip = zip::ZipArchive::new(Cursor::new(written.bundle)).unwrap();
    let mut read = |path: &str| {
        let mut text = String::new();
        zip.by_name(path)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    };
    let root = read("index.md");
    let mut concept = |kind: Name, id: Id| {
        let index = format!("{kind}/index.md");
        let path = format!("{kind}/{}.md", id.to_hex());
        assert!(root.contains(&format!("(/{index})")));
        assert!(read(&index).contains(&format!("(/{path})")));
        read(&path)
    };
    let opened = concept(TABLE_SESSION, session.0);
    assert!(opened.contains(&format!("- conversation: {}", conversation.0.to_hex())));
    assert!(!opened.contains("keeper-only"));
    let first = concept(TABLE_TURN, turn.0);
    assert!(first.contains(QUESTION));
    assert!(first.contains(&format!("(/memory.session/{}.md)", session.0.to_hex())));
    let later = concept(TABLE_MESSAGE, message.0);
    assert!(later.contains(REPLY));
    assert!(later.contains(&format!("(/memory.turn/{}.md)", turn.0.to_hex())));
    let there: OkfWritten = vault.owner(verbs::OKF_WRITE, &OkfAsked {}, elsewhere());
    assert_eq!(there.concepts, 0);
}

#[test]
fn batch_undo_archives_landed_keeper_sessions() {
    let mut vault = with_keeper();
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let log = session_log(&[("user", QUESTION, None), ("assistant", REPLY, None)]);
    let ran = run(&mut vault, source, log.as_bytes(), Some("s-1"));
    let (conversation, session, _, _) = ids();
    let key = session_key(conversation, session);
    let live = |v: &mut Vault| {
        v.owner::<_, Option<SeenRow>>(READ_ROW, &key, home())
            .is_some()
    };
    assert!(live(&mut vault));
    let batch = BatchNamed { batch: ran.batch };
    let undone: Undone = vault.owner(verbs::BATCH_UNDO, &batch, home());
    assert_eq!(undone.archived, 2, "the document and the keeper session");
    assert!(!live(&mut vault));
    let again = refused(vault.owner_answer(verbs::BATCH_UNDO, &batch, home()));
    assert_eq!(again.word, words::BATCH_UNDONE_BEFORE);
}
