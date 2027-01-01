//! A paginated connector behind the real import.source port.
use crate::fixtures::{
    attach, batches, deny_now, document, documents_of, home, installed_with, only_document,
    request, turns,
};
use core_pack_api::base::fingerprint::{Id, file_hash};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome,
    HookPoint, Pin, VerbDecl, Version,
};
use pack_source_import::forms::{
    Adapter, Counts, Described, ItemContent, ItemListed, LeftOut, LeftOutWhy, ListAsked, Listed,
    Planned, Ran, ReadAsked, Run, SourceTurn, names as form,
};
use pack_source_import::{port, purposes, verbs};
use proofs_host::{Vault, decode, models::encode};
use std::sync::{Arc, RwLock};

const PACK: Name = Name::new("drive-stand-in");
const DESCRIBE: Name = Name::new("drive-stand-in.describe");
const LIST: Name = Name::new("drive-stand-in.list");
const READ: Name = Name::new("drive-stand-in.read");

type Files = Arc<RwLock<Vec<(ItemListed, Vec<u8>)>>>;
struct Drive {
    pin: Pin,
    files: Files,
    names_its_readers: bool,
}

fn drive(standing: bool, names_its_readers: bool) -> (Vault, Run, Files) {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![
        VerbDecl::read(DESCRIBE, form::DESCRIBE_ASKED, form::DESCRIBED)
            .filling(port::SOURCE, port::DESCRIBE),
        VerbDecl::read(LIST, form::LIST_ASKED, form::LISTED).filling(port::SOURCE, port::LIST),
        VerbDecl::read(READ, form::READ_ASKED, form::ITEM_READ).filling(port::SOURCE, port::READ),
    ];
    d.ports_filled = vec![port::SOURCE];
    d.grant_asked.powers = [DESCRIBE, LIST, READ].into_iter().collect();
    let files = Files::default();
    let body = Drive {
        pin: d.pin(),
        files: files.clone(),
        names_its_readers,
    };
    let mut vault = installed_with(d, body);
    let source = attach(&mut vault, Adapter::Filler(PACK), standing);
    (vault, request(source, None, None), files)
}

impl CompiledBody for Drive {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = decode::<ActInput>(input).args;
        let files = self.files.read().unwrap();
        let output = if name == &DESCRIBE {
            encode(&Described {
                formats: vec!["text".into()],
                names_its_readers: self.names_its_readers,
                can_stay_attached: true,
                terms: "personal use".into(),
            })
        } else if name == &LIST {
            let cursor = decode::<ListAsked>(&args).cursor;
            let i = cursor.as_deref().map(decode::<usize>).unwrap_or(0);
            let items = files
                .get(i)
                .map(|(item, _)| item.clone())
                .into_iter()
                .collect();
            let next = (i + 1 < files.len()).then(|| encode(&(i + 1)));
            encode(&Listed {
                items,
                next,
                complete: true,
            })
        } else {
            assert_eq!(name, &READ);
            let asked = decode::<ReadAsked>(&args);
            files
                .iter()
                .find(|(item, _)| item.id == asked.id)
                .unwrap()
                .1
                .clone()
        };
        Ok(Answer {
            output,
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
        unreachable!()
    }
}

fn file(id: &str, body: impl serde::Serialize, readers: &[&str]) -> (ItemListed, Vec<u8>) {
    let bytes = encode(&(id, id, body, readers));
    (
        ItemListed {
            id: id.into(),
            hash: file_hash(&bytes),
        },
        bytes,
    )
}

fn text(words: &str) -> ItemContent {
    ItemContent::Document {
        text: words.into(),
        original: words.as_bytes().to_vec(),
    }
}

#[test]
fn a_connector_must_not_widen_the_audience_when_a_reader_is_missing_or_stated() {
    let guest: &[&str] = &["guest@example.com"];
    for (declared, readers) in [(true, &[][..]), (false, guest), (true, guest)] {
        let (mut vault, args, files) = drive(false, declared);
        files
            .write()
            .unwrap()
            .push(file("private", text("restricted"), readers));
        let ran: Ran = vault.owner(verbs::RUN, &args, home());
        assert_eq!((ran.counts.landed, ran.counts.left_out), (0, 1));
        assert_eq!(ran.left_out.len(), 1);
        assert_eq!(ran.left_out[0].why, LeftOutWhy::ReadersNotKept);
        assert!(crate::fixtures::stored_documents(&mut vault).is_empty());
    }
}

#[test]
fn the_first_listing_wins_even_when_a_later_page_has_the_old_hash() {
    let (mut vault, run, files) = drive(true, false);
    let tide = |words| file("tide-log", text(words), &[]);
    let item = Id::of(purposes::ITEM_KEY, &[&run.source.to_stored(), b"tide-log"]);
    *files.write().unwrap() = vec![
        file("chart", text("Harbour"), &[]),
        tide("Low water"),
        tide("High water"),
    ];
    let planned: Planned = vault.owner(verbs::PLAN, &run, home());
    assert_eq!(
        planned.counts,
        Counts {
            seen: 2,
            landed: 2,
            left_out: 1,
            ..Counts::default()
        }
    );
    let duplicate = |ordinal| LeftOut {
        item,
        ordinal,
        why: LeftOutWhy::Twice,
    };
    assert_eq!(planned.left_out, [duplicate(2)]);
    assert!(batches(&mut vault, Some(run.source)).is_empty());
    assert!(crate::fixtures::stored_documents(&mut vault).is_empty());

    *files.write().unwrap() = vec![tide("Low water")];
    let first: Ran = vault.owner(verbs::RUN, &run, home());
    assert_eq!(first.counts.landed, 1);
    *files.write().unwrap() = vec![tide("High water"), tide("Low water")];
    let plan: Planned = vault.owner(verbs::PLAN, &run, home());
    let ran: Ran = vault.owner(verbs::RUN, &run, home());
    assert_eq!(
        ran.counts,
        Counts {
            seen: 1,
            superseded: 1,
            left_out: 1,
            ..Counts::default()
        }
    );
    assert_eq!(ran.left_out, [duplicate(1)]);
    assert_eq!(plan.counts, ran.counts);
    assert_eq!(plan.left_out, ran.left_out);
    let id = only_document(&mut vault, ran.batch);
    assert_eq!(document(&mut vault, id).text, "High water");
}

#[test]
fn a_filler_that_encodes_the_ports_first_turn_form_lands_its_turns_and_one_that_states_models_hands_them_beside()
 {
    let (mut vault, run, files) = drive(false, false);
    // The original ItemContent::Turns had discriminant 1 followed by triples, with no model field.
    let first = [
        ("user", None::<i64>, "Write the note"),
        ("assistant", None, "Here it is"),
    ];
    let model = "stand-in-model-a";
    let second = [("user", "Tide table"), ("assistant", "High water at six")];
    let modern = ItemContent::TurnsAndModels {
        turns: second
            .map(|(speaker, text)| SourceTurn {
                speaker: speaker.into(),
                at_ms: None,
                text: text.into(),
            })
            .into(),
        models: vec![(1, model.into())],
    };
    *files.write().unwrap() = vec![
        file("legacy", (1u32, first.as_slice()), &[]),
        file("models", modern, &[]),
    ];
    let ran: Ran = vault.owner(verbs::RUN, &run, home());
    assert_eq!(
        ran.counts,
        Counts {
            seen: 2,
            landed: 2,
            ..Counts::default()
        }
    );
    let ids = documents_of(&mut vault, ran.batch);
    assert_eq!(ids.len(), 2);
    let mut expected = std::collections::BTreeMap::from([
        ("legacy", (first.map(|(who, _, text)| (who, text)), None)),
        ("models", (second, Some(model))),
    ]);
    for id in ids {
        let title = document(&mut vault, id).title;
        let (lines, model) = expected.remove(title.as_str()).unwrap();
        let seen = turns(&mut vault, id).turns;
        assert_eq!(seen.len(), 2);
        for (n, (who, text)) in lines.into_iter().enumerate() {
            assert_eq!(seen[n].speaker, who);
            assert_eq!(seen[n].text, text);
            assert_eq!(seen[n].model.as_deref(), [None, model][n]);
        }
    }
}

#[test]
fn an_opening_of_run_does_not_carry_the_rescan_and_the_job_itself_needs_none() {
    use core_pack_api::act_power_name;
    use core_pack_api::decls::grant::{Holder, Reach, powers};
    use pack_source_import::forms::Rescanned;
    use pack_source_import::{JOB_RESCAN, RESCAN_EVERY_MS};
    let (mut vault, run, files) = drive(true, false);
    files
        .write()
        .unwrap()
        .push(file("tide-log", text("Morning watch."), &[]));
    let source = run.source;
    vault.never_ask_for_reversible_work();
    let person = vault.let_in("Ada", None);
    let powers = [
        verbs::RUN,
        verbs::PLAN,
        verbs::READ,
        JOB_RESCAN,
        DESCRIBE,
        LIST,
        READ,
        powers::READ,
    ];
    vault.give(Holder::person(person.person), None, &powers, Reach::Vault);
    let planned: Planned = vault.done_by(Some(person.key), verbs::PLAN, &run, home());
    assert_eq!((planned.counts.landed, planned.complete), (1, true));
    let held = vault.call_as(&person.key, verbs::RUN, &run, home());
    deny_now(&mut vault, held, verbs::RUN);
    vault.give(
        Holder::person(person.person),
        None,
        &[act_power_name(verbs::RUN.as_str()).unwrap()],
        Reach::Vault,
    );
    let by_hand: Rescanned = vault.done_by(Some(person.key), JOB_RESCAN, &(), home());
    assert_eq!(
        by_hand,
        Rescanned {
            sources: 1,
            ran: 0,
            waiting: 0,
            refused: 1
        }
    );
    assert!(batches(&mut vault, Some(source)).is_empty());
    vault.machine.later(RESCAN_EVERY_MS + 1);
    vault.ticks(8);
    assert_eq!(batches(&mut vault, Some(source)).len(), 1);
}
