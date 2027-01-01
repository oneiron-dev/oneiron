use crate::Gate;
use crate::g1::{at, call, done, kept::holds, refused, with_packs};
use crate::laboratory::{
    Pack, declared, decode, grant_of, pack_of, pack_with_hooks, table, world, writes,
};
use crate::laboratory::{hook_decl, on_verb};
use crate::open::vault_place;
use core_base::register::Name;
use core_pack_api::{ActInput, Answer, HookAt, HookOutcome, OutcomeKind, PlaceFrom};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, RowKey, View};
use std::sync::{Arc, Mutex};

const DIARY: Name = Name::new("diary");
const ENTRY: Name = Name::new("diary.entry");
const WRITE_AT: Name = Name::new("diary.write_at");

pub(super) fn home() -> Place {
    world("diary home")
}

fn diary() -> Pack {
    let mut d = declared(DIARY, &[]);
    d.kinds.push(table(&ENTRY));
    let mut write = writes(&DIARY, &WRITE_AT);
    write.place = PlaceFrom::Input;
    d.verbs.push(write);
    pack_of(d, |run| {
        let text: String = run.args();
        let key = RowKey::new(ENTRY, text.as_bytes().to_vec());
        let batch = Batch::new().put(Draft::of(key, ENTRY, run.cx.place, &text));
        Ok(Answer {
            batch,
            ..Answer::default()
        })
    })
}

pub(super) fn installed_with(dir: &tempfile::TempDir, hook: Pack) -> Gate {
    let name = hook.0.name.clone();
    let gate = with_packs(dir, &[diary(), hook]);
    assert!(gate.tables.hooks.iter().any(|h| h.owner == name));
    gate
}

pub(super) enum Authority {
    WriteAtSource,
    RunBeforeAndWriteAtDestination,
}

// The hook changes the place on the input. A rewrite requires the verb at both places.
pub(super) fn rewrite_denied(authority: Authority) {
    let elsewhere = world("another world");
    let (pack, granted_at, install) = match authority {
        Authority::WriteAtSource => (Name::new("guide"), home(), None),
        Authority::RunBeforeAndWriteAtDestination => (
            Name::new("editor"),
            elsewhere,
            Some(core_pack::hooks::run_before(&WRITE_AT)),
        ),
    };
    let mut hooks = declared(pack.clone(), &[]);
    hooks.grant_asked.powers.extend(install);
    hooks.hooks.push(hook_decl(
        &format!("{pack}.steer"),
        HookAt::Before(on_verb(WRITE_AT)),
        &[OutcomeKind::Continue, OutcomeKind::Rewrite],
    ));
    let handed = Arc::new(Mutex::new(Vec::new()));
    let seen = handed.clone();
    let hooks = pack_with_hooks(
        hooks,
        |_| unreachable!("no verbs"),
        move |_, _, _, point| {
            seen.lock().unwrap().extend_from_slice(&point.args);
            let mut frame: ActInput = decode(&point.args);
            if decode::<String>(&frame.args) == "steered entry" {
                frame.place = Some(elsewhere);
                return Ok(vec![HookOutcome::Rewrite(frame.encode())]);
            }
            Ok(vec![HookOutcome::Continue])
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let mut gate = installed_with(&dir, hooks);
    let mut give = grant_of(core_decls::grant::pack_holder(&pack), &[WRITE_AT]);
    give.reach = core_grant::Reach::At(granted_at);
    done(call(
        &mut gate,
        "power",
        "grant.give",
        &give,
        vault_place(),
        at(1_500),
    ));

    let entry = |gate: &Gate, text: &str| {
        gate.store
            .snapshot()
            .get(&RowKey::new(ENTRY, text.as_bytes().to_vec()))
            .map(|row| row.place)
    };
    done(call(
        &mut gate,
        "plain",
        WRITE_AT.as_str(),
        &"plain entry",
        home(),
        at(2_000),
    ));
    assert!(holds(&handed.lock().unwrap(), b"plain entry"));
    assert_eq!(entry(&gate, "plain entry"), Some(home()));
    let refusal = refused(call(
        &mut gate,
        "steered",
        WRITE_AT.as_str(),
        &"steered entry",
        home(),
        at(2_100),
    ));
    assert_eq!(
        refusal.word,
        crate::words::HOOK_REWROTE_OUT_OF_REACH,
        "{refusal}"
    );
    assert_eq!(entry(&gate, "steered entry"), None);

    done(call(
        &mut gate,
        "owner",
        WRITE_AT.as_str(),
        &"owner entry",
        elsewhere,
        at(2_200),
    ));
    assert_eq!(entry(&gate, "owner entry"), Some(elsewhere));
    assert_eq!(
        holds(&handed.lock().unwrap(), b"owner entry"),
        granted_at == elsewhere
    );
}

#[test]
fn a_hooks_rewrite_into_an_act_its_packs_own_grant_does_not_reach_refuses_the_act() {
    rewrite_denied(Authority::WriteAtSource);
}
