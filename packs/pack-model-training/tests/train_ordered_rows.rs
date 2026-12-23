//! A cut by its writers, in the caller's order: rows two agents wrote at one place, given to `train.prepare` through
//! the Gate with the input order, the repeats and the held-out places the caller names. What a part must hold is
//! spelt out here by hand, and compared by the hash of its bytes and in the vault's stored large bytes.

#[allow(dead_code)]
#[path = "model_training/base.rs"]
mod base;
#[path = "model_training/harness.rs"]
mod harness;

use core_gate::core_body::part_a::memory::{
    PUT_ENTITY, PUT_RECORD, PutEntityInput, PutRecordInput,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::rows::memory::{RecordBody, RecordId, Source, WriterClass, record_key};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{BlobHash, Row, RowKey};
use harness::{Build, Vault, done, home, note, notes, open, refused};
use pack_model_training::forms::{
    Content, FileKind, Holdout, OccurrencePin, Order, PartPin, PrepareArgs, PrepareChoices,
    PrepareChosen, Prepared, Repeats, RunOutcome, RunRef, RunRow, RunSeen, RunState,
    SET_MEDIA_TYPE, SET_OCCURRENCES, Seat, SetSide, StartArgs, gpu,
};
use pack_model_training::{pure, verbs, words};
use proofs_host::{LetIn, decode};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn train_ordered_rows() {
    two_agents_rows_are_cut_as_they_were_asked_for();
    the_roots_a_row_connects_are_one_family_on_one_side();
    a_cut_for_training_alone_starts_with_its_training_part();
}

/// A vault where two agents may write at home, and the first may cut a set there.
fn agents() -> (Vault, LetIn, LetIn) {
    let mut vault = open();
    let first = vault.agent("the first agent");
    let second = vault.agent("the second agent");
    let cuts = [PUT_RECORD, PUT_ENTITY, verbs::PREPARE];
    for (agent, powers) in [(first, &cuts[..]), (second, &cuts[..2])] {
        let holder = Holder::person(agent.person);
        vault.give(holder, Some(roles::MEMBER), powers, Reach::At(home()));
    }
    (vault, first, second)
}

/// What an agent puts at home with a verb of the core's own: the key of its row.
fn put<T: Serialize>(vault: &mut Vault, by: LetIn, verb: Name, input: &T) -> RowKey {
    decode(&done(vault.call_at(Some(by), verb.clone(), input, home()), &verb).0)
}

fn record(text: &str) -> PutRecordInput {
    PutRecordInput {
        kind: Name::new("memory.record"),
        text: text.into(),
        fields: BTreeMap::new(),
        source: Source::Generated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: Vec::new(),
        occurred: None,
    }
}

fn fields<const N: usize>(pairs: [(&str, &str); N]) -> BTreeMap<String, String> {
    pairs
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .into()
}

fn chosen(rows: Vec<RowKey>, held_out_permille: u16, choices: PrepareChoices) -> PrepareChosen {
    let seat = Seat::Role {
        role: "chat".into(),
    };
    PrepareChosen {
        args: PrepareArgs {
            seat,
            rows,
            held_out_permille,
        },
        choices,
    }
}

/// The run as its starter reads it, the Owner (`None`) or an agent.
fn read(vault: &mut Vault, by: Option<LetIn>, run: Id) -> RunRow {
    let by = by.map(|agent| agent.key);
    let seen: RunSeen = vault.done_by(by, verbs::READ, &RunRef { run }, home());
    seen.row
}

/// The part IS these lines: its pin is the hash of exactly their bytes, and the vault's large bytes under that hash
/// hold them.
fn holds_exactly(vault: &mut Vault, part: &PartPin, lines: &[&str]) {
    let bytes: Vec<u8> = lines
        .iter()
        .flat_map(|line| line.bytes().chain([b'\n']))
        .collect();
    assert_eq!(part.hash, BlobHash::of(&bytes), "the part is {lines:?}");
    assert_eq!(part.rows as usize, lines.len());
    stored(vault, &bytes);
}

/// The vault keeps large bytes that are exactly `bytes`, used by a record of Memory's.
fn stored(vault: &mut Vault, bytes: &[u8]) {
    let name = format!("memory.record ({})", BlobHash::of(bytes).to_hex());
    let holding = vault.large_bytes_holding(bytes);
    assert!(holding.contains(&name), "{name} is stored: {holding:?}");
    vault.reopen();
}

/// MUST PROVE: an interleaved list with a repeated row, a fielded record and a readable entity, of two writers, cut in
/// the input order with its repeats and its held-out places: the stored parts are the occurrences asked for, byte for
/// byte, on each side; each line is pinned to its source; and the run names the other writer's families.
fn two_agents_rows_are_cut_as_they_were_asked_for() {
    let (mut vault, first, second) = agents();
    let mine = put(&mut vault, first, PUT_RECORD, &record("heron one"));
    let two_lines = record("teal \\ two\nin two lines");
    let theirs = put(&mut vault, second, PUT_RECORD, &two_lines);
    let markdown = PutRecordInput {
        fields: fields([
            ("media_type", "text/markdown"),
            ("body", "# Teal\r\n\t\"quoted\" \\ é\u{1}"),
        ]),
        ..record("teal three")
    };
    let with_fields = put(&mut vault, second, PUT_RECORD, &markdown);
    let contact = PutEntityInput {
        kind: Name::new("memory.contact"),
        origin: b"a contact".to_vec(),
        label: "teal contact".into(),
        fields: fields([("city", "Bergen")]),
        level: level::PRIVATE,
        written_from: Vec::new(),
    };
    let entity = put(&mut vault, second, PUT_ENTITY, &contact);
    let not_shown = PutRecordInput {
        level: level::SEALED,
        ..record("teal sealed")
    };
    let sealed = put(&mut vault, second, PUT_RECORD, &not_shown);
    let mine_too = put(&mut vault, first, PUT_RECORD, &record("heron four"));

    // Places 1, 4, 7 and 8 are held out. The row at 5 is not the first agent's to read: it is counted, and moves no
    // later place to another side.
    let request = [
        &mine,
        &theirs,
        &mine,
        &with_fields,
        &entity,
        &sealed,
        &theirs,
        &with_fields,
        &mine_too,
    ]
    .map(RowKey::clone)
    .to_vec();
    let held_out = BTreeSet::from([1, 4, 7, 8]);
    let choices = |content| PrepareChoices {
        content,
        order: Order::Input,
        repeats: Repeats::Kept,
        holdout: Holdout::Indices(held_out.clone()),
    };
    let plain = [
        "heron one",
        r"teal \\ two\nin two lines",
        "teal three",
        "teal contact",
        "heron four",
    ];
    let as_fields = [
        r#"{"text":"heron one","fields":{}}"#,
        r#"{"text":"teal \\ two\nin two lines","fields":{}}"#,
        concat!(
            r##"{"text":"teal three","fields":{"body":"# Teal\r\n\t\"quoted\" \\ é\u0001","##,
            r#""media_type":"text/markdown"}}"#
        ),
        r#"{"text":"teal contact","fields":{"city":"Bergen"}}"#,
        r#"{"text":"heron four","fields":{}}"#,
    ];
    for (content, media_type, [one, two, three, contact, four]) in [
        (Content::Text, "text/plain", plain),
        (Content::Fields, "application/x-ndjson", as_fields),
    ] {
        let asked = chosen(request.clone(), 0, choices(content));
        let cut: Prepared = vault.done_by(Some(first.key), verbs::PREPARE, &asked, home());
        holds_exactly(&mut vault, &cut.training, &[one, one, three, two]);
        holds_exactly(&mut vault, &cut.held_out, &[two, contact, three, four]);
        assert_eq!(cut.left_out, vec![(pure::LEFT_NOT_SHOWN, 1)]);
        assert_eq!(cut.exact_overlaps, 2, "two contents stand on both sides");

        let run = read(&mut vault, Some(first), cut.run);
        let mut foreign = [&theirs, &with_fields, &entity].map(pure::source_id);
        foreign.sort();
        assert_eq!(run.others_joined, foreign, "the second agent's families");
        let rows: BTreeMap<RowKey, Row> = vault.rows_and_reopen().into_iter().collect();
        for (set, side, places) in [
            (run.sets[0], SetSide::Training, [0, 2, 3, 6]),
            (run.sets[1], SetSide::HeldOut, [1, 4, 7, 8]),
        ] {
            let part: RecordBody = rows[&record_key(RecordId(set))].read().expect("a record");
            assert_eq!(part.fields[SET_MEDIA_TYPE], media_type);
            let by = (part.writer.id, part.writer.class);
            let agent = (first.person.0, WriterClass::Agent);
            assert_eq!(by, agent, "the agent's own act wrote it");
            let marks = (part.source, part.level);
            assert_eq!(marks, (Source::Generated, level::SEALED));
            let pin = |at: u32| {
                let source = request[at as usize].clone();
                OccurrencePin {
                    at,
                    version: rows[&source].version(),
                    family: pure::source_id(&source),
                    source,
                    side,
                }
            };
            let pins = postcard::to_allocvec(&places.map(pin).to_vec()).expect("encodes");
            assert_eq!(part.fields[SET_OCCURRENCES], BlobHash::of(&pins).to_hex());
            stored(&mut vault, &pins);
        }
    }
    let leaked = vault.large_bytes_holding(b"teal sealed");
    assert!(leaked.is_empty(), "nothing of a row not shown: {leaked:?}");
    vault.reopen();

    // A share beside named places, a place past the list, and bytes past the choices are refused.
    let past = PrepareChoices {
        holdout: Holdout::Indices([9].into()),
        ..PrepareChoices::default()
    };
    for asked in [
        chosen(request.clone(), 300, choices(Content::Text)),
        chosen(request.clone(), 0, past),
    ] {
        let answer = vault.call_as(&first.key, verbs::PREPARE, &asked, home());
        assert_eq!(refused(answer).word, words::INPUT_UNREADABLE);
    }
    let more = (chosen(request, 0, choices(Content::Text)), 7u8);
    let answer = vault.call_as(&first.key, verbs::PREPARE, &more, home());
    assert_eq!(refused(answer).word, words::INPUT_UNREADABLE);
}

/// The automatic split, asked for with no choice at all: a row written from a row of each agent's is taken, the two
/// roots it connects are one family, and all three lines are in the one part of that family's side.
fn the_roots_a_row_connects_are_one_family_on_one_side() {
    let (mut vault, first, second) = agents();
    let mine = put(&mut vault, first, PUT_RECORD, &record("osprey root one"));
    let theirs = put(&mut vault, second, PUT_RECORD, &record("osprey root two"));
    let from_both = PutRecordInput {
        written_from: vec![mine.clone(), theirs.clone()],
        ..record("osprey from both")
    };
    let both = put(&mut vault, first, PUT_RECORD, &from_both);
    let mut request = vec![both, mine.clone(), theirs.clone()];
    for n in 0..40 {
        let own = record(&format!("heron {n}"));
        request.push(put(&mut vault, first, PUT_RECORD, &own));
    }
    let args = chosen(request, 300, PrepareChoices::default()).args;
    let cut: Prepared = vault.done_by(Some(first.key), verbs::PREPARE, &args, home());
    assert!(cut.left_out.is_empty(), "every row: {:?}", cut.left_out);
    assert_eq!(cut.training.rows + cut.held_out.rows, 43);
    let families = cut.training.sources + cut.held_out.sources;
    assert_eq!(
        families, 41,
        "forty rows of their own and one family of three"
    );
    let root = postcard::to_allocvec((&mine).min(&theirs)).expect("encodes");
    let side = if pure::held_out(&root, 300) {
        &cut.held_out
    } else {
        &cut.training
    };
    for line in ["osprey root one", "osprey root two", "osprey from both"] {
        let holding = vault.large_bytes_holding(format!("{line}\n").as_bytes());
        vault.reopen();
        assert_eq!(holding.len(), 1, "{line} is in one part: {holding:?}");
        assert!(
            holding[0].contains(&side.hash.to_hex()),
            "{line}: the family's side"
        );
    }
    let run = read(&mut vault, Some(first), cut.run);
    assert_eq!(run.others_joined, vec![pure::source_id(&theirs)]);
}

/// A run with no held-out part has one set record, the pin of nothing for the other side, and starts.
fn a_cut_for_training_alone_starts_with_its_training_part() {
    let packs = [
        proofs_test_client::declaration(),
        pack_gpu_jobs::declaration(),
        pack_model_training::declaration(),
    ];
    let [client, jobs, train] = packs.clone();
    let build = Build::default()
        .with_pack(client, proofs_test_client::body())
        .with_pack(jobs, pack_gpu_jobs::body())
        .with_pack(train, pack_model_training::body());
    let mut vault = Vault::open(build);
    for pack in &packs {
        vault.install(pack);
    }
    let mut rows = notes(&mut vault, 2, "words to train on");
    rows.insert(1, note(&mut vault, None, "words between them"));
    let choices = PrepareChoices {
        order: Order::Input,
        holdout: Holdout::None,
        ..PrepareChoices::default()
    };
    let cut: Prepared = vault.owner(verbs::PREPARE, &chosen(rows, 0, choices), home());
    let lines = [
        "words to train on 0",
        "words between them",
        "words to train on 1",
    ];
    holds_exactly(&mut vault, &cut.training, &lines);
    let nothing = PartPin {
        hash: BlobHash::of(b""),
        rows: 0,
        sources: 0,
    };
    assert_eq!(cut.held_out, nothing);
    let sets = read(&mut vault, None, cut.run).sets;
    assert_eq!(sets.len(), 1, "the training part alone is kept");

    let start = StartArgs {
        run: cut.run,
        base: base::kept_base(&mut vault),
        recipe: "lora-small".into(),
        request: gpu::Request {
            threads: 4,
            memory_mib: 8_000,
            disk_mib: 1_000,
            devices: Vec::new(),
            tools: Vec::new(),
            whole_machine: false,
        },
        writes: vec![
            (FileKind::Weights, "adapter_model.safetensors".into()),
            (FileKind::AdapterConfig, "adapter_config.json".into()),
        ],
    };
    let started: RunOutcome = vault.owner(verbs::START, &start, home());
    let state = started.state;
    assert!(matches!(state, RunState::Ordered { .. }), "{state:?}");
}
