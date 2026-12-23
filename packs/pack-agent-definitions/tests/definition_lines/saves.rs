//! Who may save the next version, what is asked of a holder for whom may not, and what a save writes.

use crate::calls::*;
use core_gate::types::CallAnswer;
use core_grant::{EndChoice, GrantKind, Holder, Reach, words::MISSING_POWER};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::schedule::ArgSource;
use core_pack_api::definition::{
    Basis, Block, BlockKind, CellTest, FieldValue, Part, Program, Reference, Size, SortKey, When,
};
use core_pack_api::document::DocumentId;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::store::{Batch, Expected, RowKey};
use pack_agent_definitions::definition_forms::{ResolveAnswer, ResolveInput, SaveInput};
use pack_agent_definitions::forms::{AdmitArgs, Bound, Definition, MadeFromArgs, MadeSeen};
use pack_agent_definitions::{body, declaration, state_key, verbs, version_key, words};
use proofs_host::{Build, Steered, Steps, refused};
use std::sync::{Arc, Mutex};

/// An agent that may save writes the next version of a definition that stands: the same definition, its own name on the
/// version, the changed words read, and the version before as it was.
#[test]
fn an_agent_with_the_power_saves_the_next_version_of_the_same_definition() {
    let mut v = vault();
    let first = save(&mut v, None, &fields(None, heron_counter()));
    let definition = first.made.definition;
    let agent = member(&mut v, "Rewriter");
    let revised = Definition {
        instructions: "count the herons twice, then say how many".into(),
        ..heron_counter()
    };
    let second = fields(Some(first.made), revised.clone());
    let second = save(&mut v, Some(&agent), &second);
    assert_eq!(
        (second.made.definition, second.made.version),
        (definition, 2)
    );
    assert!(second.on && !second.widened);

    let now = get(&mut v, Some(&agent), definition, None);
    assert_eq!((now.made, now.newest, now.on), (second.made, 2, true));
    assert_eq!(
        (now.version_id, now.saved_by),
        (second.version_id, agent.person.0)
    );
    assert_eq!(now.fields, revised);
    let before = get(&mut v, Some(&agent), definition, Some(1));
    assert_eq!((before.made, before.fields), (first.made, heron_counter()));
}

/// One that is shown a definition and may not save it is asked for: by a Grant that keeps what it writes a proposal, or
/// with none that names the save. There is one ask, and nothing changes until a holder answers it. His yes makes that
/// one save, once, on what the definition is by then. Nobody is asked for a first save, or for one that is not shown
/// what it would change; and a save that nobody was asked about is told to read again.
#[test]
fn a_save_without_the_power_waits_for_a_holder_and_is_made_once_on_what_stands_by_then() {
    let reads = [powers::READ, verbs::GET];
    for by_a_proposal in [true, false] {
        let mut v = vault();
        let first = save(&mut v, None, &fields(None, heron_counter()));
        let definition = first.made.definition;
        let agent = v.agent("Proposer");
        let holder = Holder::person(agent.person);
        if by_a_proposal {
            let end = EndChoice::Default;
            let may = [&reads[..], &[verbs::SAVE]].concat();
            let kind = GrantKind::Proposal { end };
            v.give_of_kind(holder, None, &may, Reach::At(home()), kind);
        } else {
            v.grant(holder, None, &reads, Reach::At(home()));
        }

        let proposed = Definition {
            instructions: "count the herons twice".into(),
            ..heron_counter()
        };
        let proposal = fields(Some(first.made), proposed.clone());
        let held = v.call_as(&agent.key, verbs::SAVE, &proposal, home());
        assert!(matches!(held, CallAnswer::Held { .. }), "{held:?}");
        let asks = v.open_asks();
        let [ask] = asks.as_slice() else {
            panic!("one proposal waits: {asks:?}")
        };
        assert_eq!((ask.asker, &ask.verb), (agent.person, &Some(verbs::SAVE)));
        let live = get(&mut v, None, definition, None);
        assert_eq!((live.made, live.fields), (first.made, heron_counter()));

        let between = Definition {
            description: "Counts birds at dawn".into(),
            ..heron_counter()
        };
        let between = fields(Some(first.made), between);
        assert_eq!(save(&mut v, None, &between).made.version, 2);
        let stale = refused(v.owner_answer(verbs::SAVE, &between, home()));
        assert_eq!(stale.word, words::NOT_THE_NEWEST);

        v.done_or_confirmed(held, &verbs::SAVE);
        let live = get(&mut v, None, definition, None);
        assert_eq!((live.made.version, live.saved_by), (3, agent.person.0));
        let both = Definition {
            description: "Counts birds at dawn".into(),
            ..proposed
        };
        assert_eq!((live.fields, live.on), (both, true));
        assert!(v.open_asks().is_empty());
        v.ticks(8);
        assert_eq!(get(&mut v, None, definition, None).newest, 3);

        if by_a_proposal {
            continue;
        }
        let outsider = v.agent("Outsider");
        let unasked = [
            (&agent, fields(None, heron_counter())),
            (&outsider, proposal),
        ];
        for (who, save) in unasked {
            let refusal = refused(v.call_as(&who.key, verbs::SAVE, &save, home()));
            assert_eq!(refusal.word, MISSING_POWER);
        }
        assert!(v.open_asks().is_empty());
    }
}

/// A definition is written in blocks of every kind, with what each asks and how it is shown, a reference to a view too,
/// and read back as written. Nothing of it is asked or run: the read it names is one that no pack answers, and the
/// definition is saved, read and admitted from all the same. Who knows of one text alone reads the words, and what he
/// saves changes no other block.
#[test]
fn blocks_of_every_kind_are_kept_as_written_and_none_of_them_is_run() {
    let mut v = vault();
    let view = Reference {
        kind: Name::new("board.view"),
        line: DocumentId::head(EntityId::of(&[b"a view that nobody has"])),
        basis: Basis::Following,
    };
    let north = CellTest {
        cell: "shore".into(),
        is: vec!["north".into()],
    };
    let by_day = SortKey {
        cell: "day".into(),
        descending: true,
    };
    let at_first = When::Turn {
        from: 1,
        until: Some(3),
        part: Some(Part::State),
    };
    let text = |words: &str| FieldValue::Text(words.into());
    let blocks = |words: &str| {
        vec![
            Block::whole().with(FieldValue::Total(Size::Tokens(4_000))),
            Block::new("seen", BlockKind::Query)
                .with(FieldValue::Read(Name::new("nobody.answers")))
                .with(FieldValue::Args(vec![ArgSource::Place]))
                .with(FieldValue::Filter(vec![north.clone()]))
                .with(FieldValue::Sort(vec![by_day.clone()]))
                .with(FieldValue::Rows(3)),
            Block::new_zone("around").with(FieldValue::Total(Size::BoardPercent(20))),
            Block::new("rule", BlockKind::Text)
                .within("around")
                .with(text(words))
                .with(FieldValue::Folded(true)),
            Block::new("board", BlockKind::Reference)
                .within("around")
                .with(FieldValue::Reference(view.clone())),
            Block::new("add", BlockKind::Program)
                .with(FieldValue::Program(Program::Inline("fail()".into())))
                .with(FieldValue::When(at_first.clone())),
        ]
    };
    let named = Definition {
        bound: Bound {
            verbs: vec![verbs::GET],
            ..Bound::default()
        },
        ..heron_counter()
    };
    let first = SaveInput::Blocks {
        definition: None,
        after: None,
        fields: named.clone().into(),
        blocks: blocks("count twice"),
    };
    let first = save(&mut v, None, &first).made;
    let agent = member(&mut v, "Reader");
    let whole = |version| ResolveInput::Blocks { version, cut: None };
    let read = ask(&mut v, Some(&agent), &whole(first));
    assert_eq!(read, ResolveAnswer::Blocks(blocks("count twice")));
    let seen = get(&mut v, Some(&agent), first.definition, None);
    assert_eq!(seen.fields.instructions, "count twice");
    let listed = inspect(&mut v, Some(&agent), first).entries;
    let listed: Vec<&str> = listed.iter().map(|entry| entry.id.as_str()).collect();
    assert_eq!(listed, ["around", "rule"]);
    let admit = AdmitArgs {
        definition: first.definition,
        version: first.version,
    };
    let admitted = v.owner_answer(verbs::ADMIT, &admit, home());
    v.done_or_confirmed(admitted, &verbs::ADMIT);
    let made_from = MadeFromArgs {
        definition: first.definition,
    };
    let made: Vec<MadeSeen> = call(&mut v, None, verbs::MADE_FROM, &made_from);
    assert_eq!(made.len(), 1);

    let one_text = Definition {
        instructions: "count three times".into(),
        ..named
    };
    let second = save(&mut v, None, &fields(Some(first), one_text)).made;
    let read = ask(&mut v, None, &whole(second));
    assert_eq!(read, ResolveAnswer::Blocks(blocks("count three times")));
}

/// The rows of a save are written only where what its call read still stands: the state of the definition, which another
/// act may have stopped or retired, and a label that nobody has taken. It does not write the state itself.
#[test]
fn a_save_expects_the_state_it_read_and_a_label_nobody_took() {
    let steps = Steps::default();
    let steered = Steered::new(body(), steps.clone());
    let build = Build::default().with_pack(declaration(), steered);
    let mut v = installed(build, &[declaration()]);
    let first = save(&mut v, None, &fields(None, heron_counter())).made;
    let written: Arc<Mutex<Option<Batch>>> = Arc::default();
    let kept = written.clone();
    steps.next(verbs::SAVE, move |call| {
        let answer = call.answer()?;
        *kept.lock().unwrap() = Some(answer.batch.clone());
        Ok(answer)
    });
    let second = save(&mut v, None, &fields(Some(first), heron_counter())).made;
    let batch = written.lock().unwrap().take().expect("the save was read");
    let expected = |key: RowKey| {
        let of_the_row = batch.expects.iter().filter(|expects| expects.key == key);
        of_the_row
            .map(|expects| expects.is)
            .collect::<Vec<Expected>>()
    };
    let label = expected(version_key(&second));
    assert!(
        !label.is_empty() && label.iter().all(|is| *is == Expected::Absent),
        "{label:?}"
    );
    // The save left the state as it stood: a stop that another machine makes meanwhile is not undone by it.
    let state = state_key(&first.definition);
    let rows = v.rows_and_reopen();
    let stands = rows.iter().find(|(key, _)| *key == state);
    let (_, stands) = stands.expect("the definition has a state");
    assert_eq!(expected(state), [Expected::Version(stands.version())]);
}

// Loss guarded: a place-bound definition is widened to a Grant at the whole vault.
#[test]
fn an_admit_from_a_bound_that_names_places_is_refused_and_names_its_need() {
    let mut v = vault();
    let mut said = heron_counter();
    said.bound.places = vec![home()];
    let saved = save(&mut v, None, &fields(None, said));
    let refusal = refused(v.owner_answer(
        verbs::ADMIT,
        &AdmitArgs {
            definition: saved.made.definition,
            version: saved.made.version,
        },
        home(),
    ));
    assert!(
        refusal.word == words::NOT_BUILT && refusal.why.contains("places"),
        "{refusal:?}"
    );
    let made: Vec<MadeSeen> = call(
        &mut v,
        None,
        verbs::MADE_FROM,
        &MadeFromArgs {
            definition: saved.made.definition,
        },
    );
    assert!(made.is_empty(), "nobody was admitted: {made:?}");
}
