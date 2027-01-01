//! Note history and scratchpads through the artifact and board ports.

use crate::laboratory::{Notes, Who, id, key, note};
use core_pack_api::CompiledBody;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::carry::RunCut;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::BlobHash;
use pack_artifacts::forms::{
    Anchor, ArtifactAsked, BytesRead, CarryThread, CommentAsked, CommentOn, Commented, ReadAsked,
    TextSpan, ThreadCarried, ThreadSeen, VersionSeen,
};
use pack_artifacts::verbs as artifacts;
use pack_context_board::forms::{
    ActorClass, BuildArgs, Frame, LayoutEdit, LayoutEdits, LayoutStaged, Part, WhoFilter,
};
use pack_context_board::verbs as board;
use pack_notes::forms::{Mark, PadLineArgs, PadOpenArgs, PadState};
use pack_notes::{PACK, body, kinds, verbs, words};
use proofs_host::{Build, decode, models::encode, openings::plain};

pub(super) fn with_artifacts() -> Notes {
    let files = Build::default().with_pack(pack_artifacts::declaration(), pack_artifacts::body());
    let mut n = Notes::beside(files);
    let fillers = [
        (
            pack_artifacts::kinds::FILE.to_string(),
            Value::Name(pack_artifacts::PACK),
        ),
        (kinds::NOTE.to_string(), Value::Name(PACK)),
    ];
    n.v.put_setting(
        pack_artifacts::keys::KIND_FILLERS,
        Value::Map(fillers.into()),
    );

    n
}

pub(super) fn with_board() -> Build {
    Build::default().with_pack(
        pack_context_board::declaration(),
        pack_context_board::body(),
    )
}

pub(super) fn line(pad: Id, text: &str, mark: Option<Mark>) -> PadLineArgs {
    PadLineArgs {
        pad,
        text: text.into(),
        mark,
        pin: false,
    }
}

impl Notes {
    pub(super) fn board_lines(
        &mut self,
        who: Who,
        mode: Name,
        run: Id,
        step: Id,
    ) -> impl Iterator<Item = forms_board::FrameLine> + use<> {
        let args = BuildArgs {
            run,
            step,
            turn: None,
            part: Part::State,
            message: None,
            budget_tokens: None,
            base: None,
            filler: Some(PACK),
        };
        let frame: Frame = self.call(who, mode, &args);
        frame
            .sections
            .into_iter()
            .filter(|section| section.key == PACK.as_str())
            .flat_map(|section| section.lines)
    }
}

#[test]
fn notes_artifact_versions_lists_real_edits_and_carry_remaps_spans() {
    let mut n = with_artifacts();
    let texts = [
        "frost\nsoil",
        "é\nfrost\nsoil",
        "é\nsoil",
        "frost\nfrost\nsoil",
    ];
    let note = n.write(None, &note("research", "Seeds", texts[0]));
    let artifact = key(note);
    let asked = ArtifactAsked {
        artifact: artifact.clone(),
    };
    let editor = n.member("Bea");
    for text in &texts[1..] {
        assert_eq!(n.edit(Some(editor), note, text).note, note);
    }
    let versions: Vec<VersionSeen> = n.call(None, artifacts::VERSIONS, &asked);
    assert_eq!(versions.len(), texts.len());
    for (index, (version, text)) in versions.iter().zip(texts).enumerate() {
        assert_eq!(version.number, index as u64 + 1);
        assert_eq!(version.before, (index > 0).then_some(index as u64));
        assert_eq!(version.hash, BlobHash::of(text.as_bytes()));
        assert_eq!(version.bytes, text.len() as u64);
    }
    assert_eq!(versions[1].writer, editor.person.0);
    assert!(versions.windows(2).all(|v| v[0].written < v[1].written));
    let older = ReadAsked {
        artifact: artifact.clone(),
        version: Some(2),
        from: 0,
        len: None,
        encoding: None,
    };
    let read: BytesRead = n.call(None, artifacts::READ, &older);
    assert_eq!(read.bytes, texts[1].as_bytes());

    let locator = encode(&TextSpan { start: 0, end: 5 });
    let comment = CommentAsked {
        artifact: artifact.clone(),
        on: CommentOn::NewThread {
            version: 1,
            locator,
        },
        text: "Check the date".into(),
    };
    let made: Commented = n.call(None, artifacts::COMMENT, &comment);
    let carry = |n: &mut Notes, to| -> ThreadCarried {
        let request = CarryThread {
            artifact: artifact.clone(),
            thread: made.thread,
            to,
            pick: None,
        };
        n.call(None, artifacts::THREAD_CARRY, &request)
    };
    let moved = carry(&mut n, 2);
    assert!(moved.moved && moved.anchor == Anchor::Attached);
    let threads: Vec<ThreadSeen> = n.call(None, artifacts::THREADS, &asked);
    let span: TextSpan = decode(&threads[0].locator);
    assert_eq!(span, TextSpan { start: 2, end: 7 });
    let deleted = carry(&mut n, 3);
    assert_eq!((deleted.anchor, deleted.offers), (Anchor::Detached, 0));
    let ambiguous = carry(&mut n, 4);
    assert_eq!((ambiguous.anchor, ambiguous.offers), (Anchor::Detached, 2));
}

#[test]
fn notes_pad_open_checks_agent_run_and_board_section_honors_who_filter() {
    use proofs_host::running_pack::{Runs, START};
    use proofs_host::{Steered, Steps};

    let runs = Runs::of(PACK);
    let others = with_board().with_pack(runs.declaration(), runs.clone());
    let steps = Steps::default();
    let mut n = Notes::with_body(others, Steered::new(body(), steps.clone()));
    n.v.never_ask_for_reversible_work();
    let agent = n.v.let_in_agent("Robin", Some(n.at));
    n.v.name_agent(agent.person);
    n.grant(agent, &[START]);
    let explicit = PadOpenArgs {
        run: id("owner's run"),
    };
    let mine: PadState = n.call(None, verbs::PAD_OPEN, &explicit);

    // At the forwarded call the real run id is known. Try the caller's unrelated id,
    // then give the same body the proved id and commit only the matching open.
    steps.next(verbs::PAD_OPEN, |call| {
        let live = call.core.agent_run().expect("forwarded in an agent run");
        assert_eq!(call.answer().unwrap_err().word, words::REFUSED_BY_RULE);
        let input = plain(&PadOpenArgs { run: live.id }).encode();
        body().call(&verbs::PAD_OPEN, call.cx, call.view, &input, call.core)
    });
    let theirs: PadState = runs.answer(
        &mut n.v,
        &agent.key,
        &RunCut::default(),
        verbs::PAD_OPEN,
        &explicit,
        n.at,
    );
    for (who, pad, text) in [
        (None, mine.pad, "mulch"),
        (Some(agent), theirs.pad, "water"),
    ] {
        let _: PadState = n.call(who, verbs::PAD_LINE, &line(pad, text, None));
    }

    let mut shown = |step, who| {
        let filter = LayoutEdit::Filter {
            section: PACK.to_string(),
            who: Some(who),
            status: vec![],
        };
        let edits = LayoutEdits {
            edits: vec![filter],
        };
        let _: LayoutStaged = n.call(None, board::LAYOUT_SET, &edits);
        n.board_lines(None, board::FRAME_BUILD, explicit.run, id(step))
            .filter_map(|line| line.row)
            .collect::<Vec<_>>()
    };
    assert_eq!(shown("mine", WhoFilter::Mine), [key(mine.pad)]);
    assert_eq!(
        shown("actor", WhoFilter::Actor(agent.person.0)),
        [key(theirs.pad)]
    );
    assert!(shown("class", WhoFilter::Class(ActorClass::Human)).is_empty());
    assert!(shown("group", WhoFilter::Group(id("gardeners"))).is_empty());
}
