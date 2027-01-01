mod checkin_notifier;
mod exhaust;
mod hold_defects;
mod note_runs;
mod seat;
mod team_recipe;
#[path = "../../../test_model.rs"]
pub mod wire;
mod writer;

use core_gate::types::ReceiptEnd;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use pack_agent_definitions::forms::{DefinitionWithEntries, EntryLabel};
use pack_agent_dispatch::child_id;
use pack_agent_dispatch::forms::{Narrowing, SpawnArgs};
use pack_agent_loop::forms::SeatEnd;
use pack_notes::verbs::{ARCHIVE, CREATE};
use proofs_host::models::{encode, id};
use seat::*;

#[test]
fn dispatch_starts_one_bound_child() {
    for restart in [false, true] {
        let script = ScriptedSeat::default();
        let mut vault = open_vault(script.clone());
        let place = home();
        let prompt = create_note(&mut vault, "Brief", "write an observation", place);
        let (saved, agent) = if restart {
            let mut fields = definition_fields("worker", vec![CREATE, powers::READ], None);
            fields.models = vec!["fixture-ink".into(), "fixture-oak".into()];
            let labels = ["plan", "run"].map(|name| EntryLabel {
                name: name.into(),
                when: format!("Choose {name}"),
            });
            let fields = DefinitionWithEntries::labelled(fields, labels.into()).unwrap();
            save_and_admit(&mut vault, fields, place)
        } else {
            let verbs = vec![CREATE, powers::READ, ARCHIVE];
            let fields = definition_fields("worker", verbs, Some(pack_agent_loop::PACK));
            save_and_admit(&mut vault, fields, place)
        };
        assert_eq!(saved.made.version, 1);
        let key = id("repeat");
        let args = SpawnArgs {
            definition: saved.made.definition,
            version: (!restart).then_some(saved.made.version),
            need: Name::new("dispatch.test_need"),
            prompt: prompt.clone(),
            narrowing: (!restart).then(|| Narrowing {
                verbs: vec![CREATE],
                places: vec![place],
            }),
            id: Some(key),
        };
        let asker = vault.owner_person().0;
        let child = Id::of(
            Purpose::new("dispatch.run.id"),
            &[&asker.to_stored(), &key.to_stored()],
        );
        assert_eq!(child_id(&asker, &key), child);
        let park = |marker| SeatEnd::Parked {
            after_ms: 0,
            left: vec![marker],
        };
        let mut steps = vec![note_step("First", "on task", place, park(1))];
        if restart {
            steps.push(note_step("Second", "after reopen", place, SeatEnd::Ended));
        } else {
            let note = Id::from_stored(&prompt.key).unwrap();
            let args = encode(&pack_notes::forms::NoteNamed { note });
            steps.push(action(ARCHIVE, args, place, park(2)));
            steps.push(note_step(
                "Outside",
                "out of reach",
                elsewhere(),
                SeatEnd::Ended,
            ));
        }
        let tries = steps.len();
        script.script_child(child, steps);
        assert_eq!(start_child(&mut vault, None, &args, place).child, child);
        if restart {
            vault.reopen();
            vault.tick_reports(1);
            assert_eq!(script.seen_runs().len(), 1);
            let titles = stored_note_titles(&mut vault);
            assert!(titles.contains(&"First".into()));
            assert!(!titles.contains(&"Second".into()));
            vault.reopen();
        }
        vault.tick_reports(6);
        let seen = script.seen_runs();
        assert_eq!(seen.len(), tries);
        for (i, run) in seen.iter().enumerate() {
            assert_eq!((run.id, run.agent, run.landed), (child, agent, i as u32));
            assert_eq!(run.left, (i > 0).then(|| vec![i as u8]));
        }
        vault.tick_reports(3);
        assert_eq!(script.seen_runs().len(), tries);
        let titles = stored_note_titles(&mut vault);
        assert!(titles.contains(&"First".into()));
        assert_eq!(titles.contains(&"Second".into()), restart);
        assert!(!titles.contains(&"Outside".into()));

        let worker = Holder::person(core_pack_api::decls::people::PersonId(agent));
        let effects = Receipts::read(&vault.stored_rows());
        let writes: Vec<_> = effects
            .get(&CREATE)
            .iter()
            .filter(|r| r.actor == worker)
            .collect();
        assert_eq!(writes.len(), 2);
        let check_bridge = |r: &core_gate::types::Receipt| {
            let carried = r.carried.as_ref().unwrap();
            assert_eq!(carried.bridge, pack_agent_loop::PACK);
            assert_eq!(carried.pin, pack_agent_loop::declaration().pin());
        };
        let applied = writes.iter().filter(|r| r.end == ReceiptEnd::Applied);
        assert_eq!(applied.clone().count(), if restart { 2 } else { 1 });
        for receipt in applied {
            check_bridge(receipt);
        }
        if !restart {
            let outside = writes
                .iter()
                .find(|r| r.end == ReceiptEnd::Refused)
                .unwrap();
            assert!(matches!(
                outside.word.as_ref().map(Name::as_str),
                Some("gate.run_narrowed" | "gate.carry_outside_place")
            ));
            let archives = effects.get(&ARCHIVE);
            let [archive] = archives else {
                panic!("{archives:?}")
            };
            assert_eq!(archive.actor, worker);
            assert_eq!(archive.end, ReceiptEnd::Refused);
            assert_eq!(
                archive.word.as_ref().map(Name::as_str),
                Some("gate.run_narrowed")
            );
            check_bridge(archive);
        }
    }
}
