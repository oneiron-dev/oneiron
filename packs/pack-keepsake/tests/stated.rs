//! A keeper's account of a training: kept as given, priced once, held in the keeper's part alone.

mod support;

use core_gate::core_body::part_a::setting::{self, Slot};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, SettingsInForce};
use host_node::forms::Forms;
use pack_keepsake::forms::{Base, ProposalArgs, ReadReply, Reply, ReplyState, Stated, WhichArgs};
use pack_keepsake::{
    NO_PARENT_COPY, PACK, PARENT_ERASE_TAKES_IT, PARENTS_YES_REQUIRED, STATED_BYTES, body,
    declaration, kinds, verbs, words,
};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde_json::Value as Json;
use support::{decision, gguf_v3, proposal, require_yes};

fn home() -> Place {
    core_vault::log::log_place()
}

fn open() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    vault
}

fn forms() -> Forms {
    let core = core_gate::tables::core_decl().expect("core declaration");
    Forms::of(&core, &[declaration()], &[pack_keepsake::forms])
}

/// Every text is unlike any other in the vault, untrimmed, and longer in bytes than in letters.
fn sheet() -> Stated {
    Stated {
        base: Base::Named {
            name: "  Vellichor bäse".into(),
            revision_or_hash: "quandle/7é\n".into(),
        },
        recipe: "Ormolu steps,\r\n\tthen 仕上げ".into(),
        training_settings: "{\"zephyrine\": 0.1, \"µ\": null}".into(),
        trainer_revision: "tatterdemalion+dirty ß".into(),
        seed: Some(0),
        ran_on: "a borrowed-kiln 🌱 ".into(),
    }
}

fn texts(stated: &Stated) -> Vec<&str> {
    let mut texts = vec![
        stated.recipe.as_str(),
        &stated.training_settings,
        &stated.trainer_revision,
        &stated.ran_on,
    ];
    if let Base::Named {
        name,
        revision_or_hash,
    } = &stated.base
    {
        texts.extend([name.as_str(), revision_or_hash]);
    }
    texts
}

fn text_bytes(stated: &Stated) -> usize {
    texts(stated).iter().map(|text| text.len()).sum()
}

/// A statement whose texts come to exactly `bytes`.
fn of_bytes(bytes: usize) -> Stated {
    let mut stated = sheet();
    let more = bytes - text_bytes(&stated);
    stated.ran_on.push_str(&"x".repeat(more));
    stated
}

fn with(stated: Option<Stated>, parents: Vec<Id>, tag: &[u8]) -> ProposalArgs {
    ProposalArgs {
        stated,
        ..proposal("Spoken for", parents, gguf_v3(tag))
    }
}

fn read(vault: &mut Vault, id: Id) -> ReadReply {
    vault.owner(verbs::READ, &WhichArgs { id }, home())
}

fn agree(vault: &mut Vault, who: &LetIn, id: Id) -> ReplyState {
    let reply: Reply = vault.done_by(Some(who.key), verbs::YES, &decision(id, "yes"), home());
    reply.state
}

fn set(vault: &mut Vault, most: i64) {
    let answer = vault.set(None, STATED_BYTES, Value::Int(most));
    vault.done_or_confirmed(answer, &setting::SET);
}

fn clear(vault: &mut Vault) {
    let slot = Slot {
        key: STATED_BYTES,
        place: SettingPlace::Vault,
    };
    let answer = vault.owner_answer(setting::CLEAR, &slot, home());
    vault.done_or_confirmed(answer, &setting::CLEAR);
}

/// Every key the pack declares, with the two parent keys at their default.
fn settings(yes_required: bool, most: Option<i64>) -> SettingsInForce {
    SettingsInForce::from([
        (PARENTS_YES_REQUIRED, Value::Bool(yes_required)),
        (NO_PARENT_COPY, Value::Bool(false)),
        (PARENT_ERASE_TAKES_IT, Value::Bool(false)),
        (STATED_BYTES, most.map_or(Value::Absent, Value::Int)),
    ])
}

fn assert_over_budget(refusal: &Refusal, stated: &Stated) {
    assert_eq!(refusal.word, words::INVALID);
    assert!(refusal.why.contains("keepsake.stated_bytes"), "{refusal:?}");
    assert_silent(refusal, stated);
}

fn assert_silent(refusal: &Refusal, stated: &Stated) {
    for text in texts(stated).into_iter().filter(|text| !text.is_empty()) {
        assert!(!refusal.why.contains(text.trim()), "{refusal:?}");
    }
}

#[test]
fn every_statement_reads_back_as_given_after_a_keep_a_promotion_and_a_reopen() {
    let scratch = Stated {
        base: Base::FromScratch,
        seed: None,
        ..sheet()
    };
    let seeded = Stated {
        seed: Some(u64::MAX),
        ..scratch.clone()
    };
    let json_of = |stated: &Stated| Some(serde_json::to_value(stated).unwrap());
    let mut seed_left_out = json_of(&scratch);
    let fields = seed_left_out.as_mut().unwrap().as_object_mut().unwrap();
    assert_eq!(fields.remove("seed"), Some(Json::Null));
    // What the caller writes at `stated`, or nothing at all, and what it says from then on.
    let cases = [
        (None, None),
        (Some(Json::Null), None),
        (seed_left_out, Some(scratch.clone())),
        (json_of(&scratch), Some(scratch)),
        (json_of(&seeded), Some(seeded)),
        (json_of(&sheet()), Some(sheet())),
    ];

    let forms = forms();
    let mut vault = open();
    let owner = vault.owner_person().0;
    let mut kept = Vec::new();
    for strict in [false, true] {
        if strict {
            require_yes(&mut vault);
        }
        for (given, meant) in &cases {
            let mut args = serde_json::to_value(with(None, vec![owner], b"spoken")).unwrap();
            let fields = args.as_object_mut().unwrap();
            fields.remove("stated");
            fields.extend(given.clone().map(|given| ("stated".to_owned(), given)));
            let frame = ActInput {
                args: forms
                    .rpc_request_bytes(&verbs::PROPOSE, args)
                    .expect("binding")
                    .expect("a proposal"),
                ..ActInput::default()
            };
            let answer = vault.owner_frame(verbs::PROPOSE, frame, home());
            let Reply { id, state } = decode(&done(answer, &verbs::PROPOSE).0);
            if strict {
                assert_eq!(state, ReplyState::Proposed);
                assert_eq!(&read(&mut vault, id).stated, meant);
                let last: Reply = vault.owner(verbs::YES, &decision(id, ""), home());
                assert_eq!(last.state, ReplyState::Kept);
            } else {
                assert_eq!(state, ReplyState::Kept);
            }
            kept.push((id, meant));
        }
    }
    for reopened in [false, true] {
        if reopened {
            vault.reopen();
        }
        for (id, meant) in &kept {
            let answer = vault.owner_answer(verbs::READ, &WhichArgs { id: *id }, home());
            let output = done(answer, &verbs::READ).0;
            assert_eq!(&&decode::<ReadReply>(&output).stated, meant);
            let shown = forms.rpc_result_value(&verbs::READ, &output).unwrap();
            assert_eq!(shown["stated"], serde_json::to_value(meant).unwrap());
        }
    }
}

#[test]
fn the_budget_is_exact_and_live_but_never_reprices_an_admitted_draft() {
    let mut vault = open();
    let owner = vault.owner_person().0;
    let other = vault.let_in("Lark", Some(home()));
    let propose = |vault: &mut Vault, stated: Option<Stated>, tag: &[u8]| -> CallAnswer {
        let args = with(stated, vec![owner, other.person.0], tag);
        vault.owner_answer(verbs::PROPOSE, &args, home())
    };
    let check_edge = |vault: &mut Vault, most: usize| {
        let answer = propose(vault, Some(of_bytes(most)), b"within");
        let reply: Reply = decode(&done(answer, &verbs::PROPOSE).0);
        assert_eq!(read(vault, reply.id).stated, Some(of_bytes(most)));
        let over = of_bytes(most + 1);
        let refusal = refused(propose(vault, Some(over.clone()), b"never taken in"));
        assert_over_budget(&refusal, &over);
        assert!(vault.large_bytes_holding(b"never taken in").is_empty());
        vault.reopen();
    };
    let taken = |vault: &mut Vault, tag: &[u8]| {
        let answer = propose(vault, Some(of_bytes(70_000)), tag);
        let reply: Reply = decode(&done(answer, &verbs::PROPOSE).0);
        assert_eq!(read(vault, reply.id).stated, Some(of_bytes(70_000)));
    };
    // Nothing is set: more than the 65,536 bytes that were once the most are taken.
    taken(&mut vault, b"no limit is set");
    set(&mut vault, 65_536);
    check_edge(&mut vault, 65_536);
    set(&mut vault, 200);
    check_edge(&mut vault, 200);
    clear(&mut vault);
    taken(&mut vault, b"and none again");

    let wordless = |base| Stated {
        base,
        recipe: String::new(),
        training_settings: String::new(),
        trainer_revision: String::new(),
        seed: Some(1),
        ran_on: String::new(),
    };
    let unnamed = Base::Named {
        name: String::new(),
        revision_or_hash: String::new(),
    };
    for most in [0, -1, i64::MIN] {
        set(&mut vault, most);
        let silent = [
            None,
            Some(wordless(Base::FromScratch)),
            Some(wordless(unnamed.clone())),
        ];
        for stated in silent {
            let answer = propose(&mut vault, stated.clone(), b"within");
            let reply: Reply = decode(&done(answer, &verbs::PROPOSE).0);
            assert_eq!(read(&mut vault, reply.id).stated, stated);
        }
        let one_byte = Stated {
            recipe: "§".into(),
            ..wordless(Base::FromScratch)
        };
        let refusal = refused(propose(&mut vault, Some(one_byte.clone()), b"within"));
        assert_over_budget(&refusal, &one_byte);
    }

    clear(&mut vault);
    require_yes(&mut vault);
    let answer = propose(&mut vault, Some(of_bytes(300)), b"admitted");
    let Reply { id, state } = decode(&done(answer, &verbs::PROPOSE).0);
    assert_eq!(state, ReplyState::Proposed);
    set(&mut vault, 1);
    assert_over_budget(
        &refused(propose(&mut vault, Some(of_bytes(300)), b"admitted")),
        &of_bytes(300),
    );
    assert_eq!(read(&mut vault, id).stated, Some(of_bytes(300)));
    assert_eq!(agree(&mut vault, &other, id), ReplyState::Proposed);
    assert_eq!(read(&mut vault, id).stated, Some(of_bytes(300)));
    let last: Reply = vault.owner(verbs::YES, &decision(id, ""), home());
    assert_eq!(last.state, ReplyState::Kept);
    let promoted = read(&mut vault, id);
    assert_eq!(promoted.stated, Some(of_bytes(300)));
    assert_eq!(promoted.settings_at_keep, Some(settings(true, Some(1))));
}

#[test]
fn the_settings_at_keep_name_the_limit_of_that_moment_even_when_nothing_is_stated() {
    let mut vault = open();
    let owner = vault.owner_person().0;
    let unstated = with(None, vec![owner], b"unstated");

    let first: Reply = vault.owner(verbs::PROPOSE, &unstated, home());
    assert_eq!(first.state, ReplyState::Kept);
    let kept = read(&mut vault, first.id);
    assert_eq!(kept.stated, None);
    assert_eq!(kept.settings_at_keep, Some(settings(false, None)));

    // A draft takes the limit in force at its keep, not the one it was proposed under.
    require_yes(&mut vault);
    let second: Reply = vault.owner(verbs::PROPOSE, &unstated, home());
    assert_eq!(second.state, ReplyState::Proposed);
    assert_eq!(read(&mut vault, second.id).settings_at_keep, None);
    set(&mut vault, 7);
    let last: Reply = vault.owner(verbs::YES, &decision(second.id, ""), home());
    assert_eq!(last.state, ReplyState::Kept);
    let promoted = read(&mut vault, second.id);
    assert_eq!(promoted.stated, None);
    assert_eq!(promoted.settings_at_keep, Some(settings(true, Some(7))));

    clear(&mut vault);
    assert_eq!(read(&mut vault, first.id), kept);
    assert_eq!(read(&mut vault, second.id), promoted);
}

fn person(who: &LetIn) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, who.person.0)
}

fn switch(vault: &mut Vault, verb: Name) {
    done(vault.owner_answer(verb.clone(), &PACK, home()), &verb);
}

/// The whole Store holds each text in rows of `table` alone, or nowhere, and never in a file.
fn assert_stands_only_in(vault: &mut Vault, stated: &Stated, table: Option<Name>) {
    let rows: Vec<_> = table.iter().map(|t| format!("{t} ({t})")).collect();
    for text in texts(stated) {
        assert_eq!(vault.tables_holding(text.as_bytes()), rows, "{text:?}");
        assert!(vault.large_bytes_holding(text.as_bytes()).is_empty());
    }
    vault.reopen();
}

/// Proposed by `keeper` and kept by the yes of `last`, after the keeper's own if a parent too.
fn keep(
    vault: &mut Vault,
    keeper: &LetIn,
    last: &LetIn,
    keeper_is_parent: bool,
    stated: &Stated,
) -> Id {
    let mut parents = vec![last.person.0];
    if keeper_is_parent {
        parents.push(keeper.person.0);
    }
    let args = with(Some(stated.clone()), parents, b"owned");
    let Reply { id, state } = vault.done_by(Some(keeper.key), verbs::PROPOSE, &args, home());
    assert_eq!(state, ReplyState::Proposed);
    assert_stands_only_in(vault, stated, Some(kinds::DRAFT));
    if keeper_is_parent {
        assert_eq!(agree(vault, keeper, id), ReplyState::Proposed);
    }
    assert_eq!(agree(vault, last, id), ReplyState::Kept);
    id
}
