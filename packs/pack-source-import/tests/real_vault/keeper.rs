use crate::conversation::{Turn, keeper};
use crate::fixtures::{
    documents_of, elsewhere, home, installed_with, nested_call, request, signed, turns, with_relay,
};
use crate::models::session_log;
use core_gate::call::words::VALUE_NEVER_HELD;
use core_gate::core_body::part_a::memory::{READ_ROW, SeenRow};
use core_gate::kinds::{
    TABLE_HELD, TABLE_SESSION_BINDING, TABLE_SESSION_SPAN, TABLE_SESSION_UPLOAD,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{EndChoice, GrantKind, Holder, Reach, powers};
use core_pack_api::rows::conversation::{SessionBody, TABLE_MESSAGE, TABLE_SESSION, TABLE_TURN};
use core_pack_api::rows::store::RowKey;
use pack_source_import::forms::{
    Adapter, Attach, BatchNamed, Format, OkfAsked, OkfWritten, Ran, SessionAsked, SessionImported,
    SourceStated, Undone, UploadPut, Uploaded,
};
use pack_source_import::{verbs, words};
use pack_talk::powers as talk;
use pack_talk::session::{ReadSessionArgs, SessionRead};
use pack_talk::verbs::READ_SESSION;
use proofs_host::{KeyHandle, Vault, decode, refused};
use serde_json::Value;
use std::io::{Cursor, Read};

const QUESTION: &str = "When is high water?";
const REPLY: &str = "High water at six.";

fn row_id(key: &RowKey) -> Id {
    Id::from_stored(key.key.last_chunk::<33>().unwrap()).unwrap()
}

fn session(v: &mut Vault) -> (RowKey, SessionBody) {
    let mut rows = v
        .rows_and_reopen()
        .into_iter()
        .filter(|(key, _)| key.table == TABLE_SESSION);
    let (key, row) = rows.next().expect("one keeper session");
    assert!(rows.next().is_none());
    (key, row.read_in_form().unwrap())
}

#[test]
fn okf_write_exports_g50_sessions_turns_and_messages() {
    let (d, keeper) = keeper();
    let mut vault = installed_with(d, keeper);
    let posted = Turn {
        session_kept: b"keeper-only".to_vec(),
        message: Some(REPLY.into()),
        ..Turn::new("question", QUESTION)
    }
    .post(&mut vault, None, home());
    let (key, opened) = session(&mut vault);
    let (conversation, session) = (opened.conversation.0, row_id(&key));
    let (turn, message) = (row_id(&posted.turn), row_id(&posted.message.unwrap()));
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
    let opened = concept(TABLE_SESSION, session);
    assert!(opened.contains(&format!("- conversation: {}", conversation.to_hex())));
    assert!(!opened.contains("keeper-only"));
    let first = concept(TABLE_TURN, turn);
    assert!(first.contains(QUESTION));
    assert!(first.contains(&format!("(/memory.session/{}.md)", session.to_hex())));
    let later = concept(TABLE_MESSAGE, message);
    assert!(later.contains(REPLY));
    assert!(later.contains(&format!("(/memory.turn/{}.md)", turn.to_hex())));
    let there: OkfWritten = vault.owner(verbs::OKF_WRITE, &OkfAsked {}, elsewhere());
    assert_eq!(there.concepts, 0);
}

fn token(tag: char) -> String {
    format!("sk-proj-{}", tag.to_string().repeat(40))
}
fn log(question: &str, reply: &str) -> String {
    session_log(&[("user", question, None), ("assistant", reply, None)])
}

fn import(v: &mut Vault, who: Option<KeyHandle>, upload: &UploadPut) -> (Id, RowKey) {
    let attach = Attach {
        adapter: Adapter::Shipped(Format::ClaudeCodeLog),
        standing: false,
    };
    let source: SourceStated = signed(v, who, verbs::SOURCE_ATTACH, &attach);
    let uploaded: Uploaded = signed(v, who, verbs::UPLOAD_PUT, upload);
    assert_eq!(uploaded.len, upload.bytes.len() as u64);
    let args = request(source.source, Some(uploaded.upload), Some("s-1"));
    let ran: Ran = signed(v, who, verbs::RUN, &args);
    assert!(!ran.upload_kept);
    assert_eq!(ran.counts.landed, 1);
    (ran.batch, session(v).0)
}

fn check_custody(v: &mut Vault, secrets: &[&str]) {
    let rows = v.rows_and_reopen();
    let count = |name: Name| rows.iter().filter(|(k, _)| k.table == name).count();
    assert_eq!(count(TABLE_HELD), 0);
    assert_eq!(count(TABLE_SESSION_UPLOAD), 0);
    assert!(count(TABLE_SESSION_SPAN) >= secrets.len());
    for (key, row) in rows {
        for secret in secrets {
            assert!(
                !row.body
                    .windows(secret.len())
                    .any(|w| w == secret.as_bytes()),
                "plaintext in {}",
                key.table
            );
        }
    }
}

#[derive(Clone, Copy)]
enum Reader {
    Member(KeyHandle),
    Owner,
    Nested,
}
impl Reader {
    fn read(self, v: &mut Vault, args: &ReadSessionArgs) -> Value {
        let page: SessionRead = match self {
            Self::Nested => {
                let called = nested_call(v, READ_SESSION, args);
                assert_eq!(called.refused, None);
                decode(&called.done.expect("nested Talk read"))
            }
            Self::Owner => signed(v, None, READ_SESSION, args),
            Self::Member(key) => signed(v, Some(key), READ_SESSION, args),
        };
        page.0
    }
}

fn reader(v: &mut Vault) -> Reader {
    let bob = v.let_in("bob", Some(home()));
    v.give(
        Holder::person(bob.person),
        None,
        &[talk::READ, verbs::READ, powers::READ],
        Reach::At(home()),
    );
    Reader::Member(bob.key)
}

#[test]
fn import_run_seals_secret_spans_masks_non_ingester_and_reconstructs_for_owner() {
    let mut v = with_relay();
    v.never_ask_for_reversible_work();
    let alice = v.let_in("alice", Some(home()));
    let bob = reader(&mut v);
    let proposer = v.let_in_agent("proposer", None);
    let reach = Reach::At(home());
    let rights = [
        verbs::UPLOAD_PUT,
        verbs::SOURCE_ATTACH,
        verbs::RUN,
        verbs::READ,
        talk::SESSION_INGEST,
        talk::READ,
        powers::READ,
    ];
    v.give(Holder::person(alice.person), None, &rights, reach);
    v.give_of_kind(
        Holder::person(proposer.person),
        None,
        &[verbs::UPLOAD_PUT],
        reach,
        GrantKind::Proposal {
            end: EndChoice::Never,
        },
    );

    let secret = token('A');
    let marker = "RUNCUSTODY01";
    let dashes = "-".repeat(5);
    let label = ["RSA ", "PRIVATE ", "KEY"].concat();
    let body = format!("MIIEowIBAAKCAQEA{marker}").repeat(4);
    let cert = format!("{dashes}BEGIN {label}{dashes}\n{body}\n{dashes}END {label}{dashes}");
    let question = format!("Use key {secret} to inspect the harbour.");
    let reply = format!("Loaded cert:\n{cert}\nDone.");
    let log = log(&question, &reply);
    let upload = UploadPut {
        bytes: log.as_bytes().to_vec(),
    };
    let held = refused(v.call_signed(&proposer.key, verbs::UPLOAD_PUT, &upload, home()));
    assert_eq!(held.word, VALUE_NEVER_HELD);

    let (batch, key) = import(&mut v, Some(alice.key), &upload);
    check_custody(&mut v, &[&secret, marker]);
    assert!(
        v.rows_and_reopen()
            .iter()
            .any(|(k, _)| k.table == TABLE_SESSION_BINDING)
    );
    let [doc]: [_; 1] = documents_of(&mut v, batch).try_into().unwrap();
    let turns = turns(&mut v, doc).turns;
    let hidden = question.replace(&secret, &"*".repeat(secret.len()));
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0].text, hidden);
    assert!(!turns[1].text.contains(marker));

    let start = ReadSessionArgs::start(row_id(&key));
    let binding = bob.read(&mut v, &start)["raw"]["binding"].clone();
    let raw = ReadSessionArgs {
        binding: Some(serde_json::from_value(binding).unwrap()),
        offset: Some(0),
        ..start.clone()
    };
    let mut masked = None;
    for (reader, original) in [
        (bob, false),
        (Reader::Member(alice.key), true),
        (Reader::Owner, true),
        (Reader::Nested, false),
    ] {
        let page = reader.read(&mut v, &start);
        let range = reader.read(&mut v, &raw);
        let bytes: Vec<u8> = serde_json::from_value(range["bytes"].clone()).unwrap();
        let text = |n: usize| page["messages"][n]["content"].as_str().unwrap();
        assert_eq!(bytes.len(), log.len());
        if original {
            assert_eq!(page["spans"].as_array().unwrap().len(), 2);
            assert_eq!(text(0), question);
            assert_eq!(text(1), reply);
            assert_eq!(bytes, upload.bytes);
        } else {
            assert!(page.get("spans").is_none());
            assert_eq!(text(0), hidden);
            assert!(!text(1).contains(marker));
            assert!(text(1).contains("Loaded cert:") && text(1).contains("Done."));
            for needle in [secret.as_bytes(), marker.as_bytes()] {
                assert!(!bytes.windows(needle.len()).any(|w| w == needle));
            }
            let offset = log.find("harbour").unwrap();
            assert_eq!(&bytes[offset..offset + "harbour".len()], b"harbour");
            assert_eq!(masked.get_or_insert_with(|| bytes.clone()), &bytes);
        }
    }
}

#[test]
fn batch_undo_archives_plain_and_sealed_keeper_sessions() {
    for sealed in [false, true] {
        let mut v = with_relay();
        v.never_ask_for_reversible_work();
        let bob = reader(&mut v);
        let secret = token('U');
        let question = if sealed {
            format!("Rotate {secret} before docking.")
        } else {
            QUESTION.to_owned()
        };
        let upload = UploadPut {
            bytes: log(&question, REPLY).into_bytes(),
        };
        let (batch, key) = import(&mut v, None, &upload);
        let live = |v: &mut Vault| {
            v.owner::<_, Option<SeenRow>>(READ_ROW, &key, home())
                .is_some()
        };
        assert!(live(&mut v));
        let start = ReadSessionArgs::start(row_id(&key));
        let owner = Reader::Owner.read(&mut v, &start);
        assert_eq!(owner["messages"][0]["content"], question);
        if sealed {
            assert_eq!(owner["spans"].as_array().unwrap().len(), 1);
        }
        let page = bob.read(&mut v, &start);
        assert!(page.get("spans").is_none());
        assert_eq!(
            page["messages"][0]["content"],
            question.replace(&secret, &"*".repeat(secret.len()))
        );

        let args = BatchNamed { batch };
        let undone: Undone = v.owner(verbs::BATCH_UNDO, &args, home());
        assert_eq!(undone.archived, 2);
        assert!(!live(&mut v));
        assert_eq!(
            refused(v.owner_answer(READ_SESSION, &start, home())).word,
            pack_talk::words::LINK_REFUSED
        );
        assert_eq!(
            refused(v.owner_answer(verbs::BATCH_UNDO, &args, home())).word,
            words::BATCH_UNDONE_BEFORE
        );
        if sealed {
            check_custody(&mut v, &[&secret]);
        }
    }
}

#[test]
fn replays_are_local_to_the_project_even_with_the_same_native_session() {
    let mut vault = with_relay();
    let args: SessionAsked = serde_json::from_value(serde_json::json!({
        "harness":"claude-code", "native":"s-1", "bytes":log(QUESTION, REPLY).as_bytes(),
    }))
    .unwrap();
    let [north, south] = ["north", "south"].map(|name| vault.start_project(name, home().world));
    let sessions = [home(), north, south].map(|place| {
        let first: SessionImported = vault.owner(verbs::SESSION, &args, place);
        assert_eq!(first.added, Some(2));
        (place, first.session.unwrap())
    });
    let ids: std::collections::BTreeSet<_> = sessions.map(|(_, id)| id).into();
    assert_eq!(ids.len(), sessions.len());
    for (place, id) in sessions {
        let replay: SessionImported = vault.owner(verbs::SESSION, &args, place);
        assert_eq!(replay, SessionImported::landed(id, 0));
    }
}
