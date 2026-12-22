//! A keeper's account of a training: kept as given, priced once, held in the keeper's part alone.

mod support;

use core_gate::core_body::part_a::setting::{self, Slot};
use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_memory::lineage::lineage_of;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::memory::{
    Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, TABLE_ENTITY, WriteContext,
    Writer, WriterClass,
};
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Draft, KindDecl, Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall,
    SettingsInForce,
};
use host_node::forms::Forms;
use pack_keepsake::custody::kept_key;
use pack_keepsake::forms::{
    Base, CopyReply, ProposalArgs, ProposalFile, ReadReply, Reply, ReplyState, Stated, WhichArgs,
};
use pack_keepsake::{
    NO_PARENT_COPY, PACK, PARENT_ERASE_TAKES_IT, PARENTS_YES_REQUIRED, STATED_BYTES, body,
    declaration, kinds, verbs, words,
};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde_json::{Value as Json, json};
use std::cell::Cell;
use std::collections::BTreeSet;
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
fn settings(yes_required: bool, most: i64) -> SettingsInForce {
    SettingsInForce::from([
        (PARENTS_YES_REQUIRED, Value::Bool(yes_required)),
        (NO_PARENT_COPY, Value::Bool(false)),
        (PARENT_ERASE_TAKES_IT, Value::Bool(false)),
        (STATED_BYTES, Value::Int(most)),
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
    check_edge(&mut vault, 65_536);
    set(&mut vault, 200);
    check_edge(&mut vault, 200);
    clear(&mut vault);
    check_edge(&mut vault, 65_536);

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
    assert_eq!(promoted.settings_at_keep, Some(settings(true, 1)));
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
    assert_eq!(kept.settings_at_keep, Some(settings(false, 65_536)));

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
    assert_eq!(promoted.settings_at_keep, Some(settings(true, 7)));

    clear(&mut vault);
    assert_eq!(read(&mut vault, first.id), kept);
    assert_eq!(read(&mut vault, second.id), promoted);
}

#[test]
fn the_request_id_freezes_the_statement_and_no_refused_proposal_stages_a_file() {
    let mut vault = open();
    let owner = vault.owner_person();
    let at = Moment(vault.now());
    let snapshot = vault.host().gate().store_snapshot();
    // One act, one moment and one draw of randomness, so only the terms can move the id.
    let propose = |args: &ProposalArgs, most: usize| -> (Result<Id, Refusal>, usize) {
        let cx = ActContext {
            actor: Holder::person(owner),
            for_whom: Holder::person(owner),
            place: home(),
            settings: settings(false, most as i64),
            at,
            act: Id::of(Purpose::new("keepsake.stated_test"), &[b"act"]),
            scope: ScopeValue::nothing(owner.0, at),
        };
        let core = OneAct {
            writer: Writer {
                id: owner.0,
                class: WriterClass::Human,
            },
            staged: Cell::new(0),
        };
        let frame = ActInput {
            args: postcard::to_allocvec(args).unwrap(),
            ..ActInput::default()
        };
        let answer = body().call(&verbs::PROPOSE, &cx, &snapshot, &frame.encode(), &core);
        let id = answer.map(|answer| decode::<Reply>(&answer.output).id);
        (id, core.staged.get())
    };
    let args = |stated: Option<Stated>| with(stated, vec![owner.0], b"frozen");

    let base = |name: &str, revision_or_hash: &str| Base::Named {
        name: name.into(),
        revision_or_hash: revision_or_hash.into(),
    };
    let statements = [
        None,
        Some(sheet()),
        Some(Stated {
            seed: None,
            ..sheet()
        }),
        Some(Stated {
            seed: Some(1),
            ..sheet()
        }),
        Some(Stated {
            base: Base::FromScratch,
            ..sheet()
        }),
        Some(Stated {
            base: base("ab", "c"),
            ..sheet()
        }),
        Some(Stated {
            base: base("a", "bc"),
            ..sheet()
        }),
        Some(Stated {
            recipe: sheet().training_settings,
            training_settings: sheet().recipe,
            ..sheet()
        }),
        Some(Stated {
            trainer_revision: sheet().ran_on,
            ran_on: sheet().trainer_revision,
            ..sheet()
        }),
    ];
    let mut ids = BTreeSet::new();
    for stated in &statements {
        let (id, staged) = propose(&args(stated.clone()), 65_536);
        let id = id.expect("proposes");
        assert_eq!(staged, 1);
        assert_eq!(propose(&args(stated.clone()), 65_536).0, Ok(id));
        assert!(ids.insert(id), "{stated:?} shares its id with another");
    }

    let spoken = args(Some(sheet()));
    let bytes = text_bytes(&sheet());
    let (exact, staged) = propose(&spoken, bytes);
    assert!(exact.is_ok());
    assert_eq!(staged, 1);
    let (over, staged) = propose(&spoken, bytes - 1);
    assert_over_budget(&over.unwrap_err(), &sheet());
    assert_eq!(staged, 0);

    // What is stated never vouches for a file.
    let good = spoken.file.clone();
    let not_a_model = b"no GGUF here".to_vec();
    let wrong_files = [
        ProposalFile {
            name: "other.gguf".into(),
            ..good.clone()
        },
        ProposalFile {
            hash: BlobHash::of(b"other"),
            ..good.clone()
        },
        ProposalFile {
            size: good.size + 1,
            ..good.clone()
        },
        ProposalFile {
            hash: BlobHash::of(&not_a_model),
            size: not_a_model.len() as u64,
            bytes: not_a_model,
            ..good
        },
    ];
    for file in wrong_files {
        let wrong = ProposalArgs {
            file,
            ..spoken.clone()
        };
        let (answer, staged) = propose(&wrong, 65_536);
        let refusal = answer.unwrap_err();
        assert_eq!(refusal.word, words::INVALID);
        assert_silent(&refusal, &sheet());
        assert_eq!(staged, 0);
    }
}

#[test]
fn a_statement_has_no_room_for_another_field_or_a_trailing_byte() {
    let mut vault = open();
    let owner = vault.owner_person().0;
    let forms = forms();
    let at_the_door = |args: Json| forms.rpc_request_bytes(&verbs::PROPOSE, args).unwrap();
    let good = serde_json::to_value(with(Some(sheet()), vec![owner], b"strict")).unwrap();
    assert!(at_the_door(good.clone()).is_ok());

    // The keeper is the person who proposes. Nothing said can name another.
    let extras = [
        ("", "keeper"),
        ("/stated", "keeper"),
        ("/stated", "stated_by"),
        ("/stated/base", "from_scratch"),
        ("/stated/base/named", "keeper"),
    ];
    for (at, field) in extras {
        let mut bad = good.clone();
        bad.pointer_mut(at).unwrap()[field] = json!(owner.to_hex());
        assert!(at_the_door(bad.clone()).is_err(), "{at}/{field}");
        assert!(serde_json::from_value::<ProposalArgs>(bad).is_err());
    }
    let needed = [
        "base",
        "recipe",
        "training_settings",
        "trainer_revision",
        "ran_on",
    ];
    for field in needed {
        let mut bad = good.clone();
        bad["stated"].as_object_mut().unwrap().remove(field);
        assert!(at_the_door(bad).is_err(), "{field} is not optional");
    }

    let whole = postcard::to_allocvec(&with(None, vec![owner], b"strict")).unwrap();
    let trailing = [&whole[..], &[0]].concat();
    let untagged = whole[..whole.len() - 1].to_vec();
    for args in [trailing, untagged] {
        let frame = ActInput {
            args,
            ..ActInput::default()
        };
        let refusal = refused(vault.owner_frame(verbs::PROPOSE, frame, home()));
        assert_eq!(refusal.word, words::INVALID);
    }
}

fn person(who: &LetIn) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, who.person.0)
}

fn switch(vault: &mut Vault, verb: Name) {
    done(vault.owner_answer(verb.clone(), &PACK, home()), &verb);
}

fn erase_with_the_pack_off(vault: &mut Vault, who: &LetIn) {
    switch(vault, Name::new("pack.switch_off"));
    vault.erase(&person(who), home());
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

fn keeper_and_parent(vault: &mut Vault) -> [LetIn; 2] {
    let people = ["Aster", "Lark"].map(|name| vault.let_in(name, Some(home())));
    let keeper = Holder::person(people[0].person);
    vault.give(keeper, None, &[verbs::PROPOSE], Reach::Vault);
    require_yes(vault);
    people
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

#[test]
fn a_kept_statement_is_the_original_keepers_and_leaves_the_store_only_with_them() {
    for keeper_is_parent in [true, false] {
        let mut vault = open();
        let [keeper, last] = keeper_and_parent(&mut vault);
        // Naming someone else in the text does not make it theirs.
        let stated = Stated {
            ran_on: format!("the kiln of {}", last.person.0.to_hex()),
            ..sheet()
        };
        let id = keep(&mut vault, &keeper, &last, keeper_is_parent, &stated);

        // One part holds it, written from the keeper alone, whoever voted last.
        assert_stands_only_in(&mut vault, &stated, Some(kinds::DECISION));
        let snapshot = vault.host().gate().store_snapshot();
        let recipe = stated.recipe.as_bytes();
        let holders: Vec<_> = snapshot
            .scan(&kinds::DECISION, &[])
            .into_iter()
            .filter(|(_, row)| row.body.windows(recipe.len()).any(|bytes| bytes == recipe))
            .map(|(key, _)| RowKey::new(kinds::DECISION, key))
            .collect();
        assert_eq!(holders.len(), 1);
        let sources = lineage_of(&snapshot, &holders[0]).unwrap().written_from;
        assert_eq!(sources, BTreeSet::from([person(&keeper)]));
        let kept = read(&mut vault, id);
        assert_eq!(kept.stated, Some(stated.clone()));
        assert_eq!(kept.keeper, Some(keeper.person.0));
        let copy: CopyReply = vault.owner(verbs::COPY, &WhichArgs { id }, home());
        assert_eq!(copy.record.stated, kept.stated);

        erase_with_the_pack_off(&mut vault, &last);
        assert_stands_only_in(&mut vault, &stated, Some(kinds::DECISION));
        switch(&mut vault, Name::new("pack.switch_on"));
        let without_last = read(&mut vault, id);
        assert!(!without_last.summary.parents.contains(&last.person.0));
        assert_eq!(without_last.stated, kept.stated);
        assert_eq!(without_last.keeper, kept.keeper);

        erase_with_the_pack_off(&mut vault, &keeper);
        assert_stands_only_in(&mut vault, &stated, None);
        switch(&mut vault, Name::new("pack.switch_on"));
        let without_keeper = read(&mut vault, id);
        assert_eq!(without_keeper.stated, None);
        assert_eq!(without_keeper.keeper, None);
        assert_eq!(without_keeper.summary.name, None);
        assert_eq!(without_keeper.summary.made, None);
        assert_eq!(without_keeper.file, kept.file);
    }
}

#[test]
fn with_parent_erase_on_a_statement_goes_with_the_model_or_alone_with_a_separate_keeper() {
    // Is the keeper a parent too? Is the keeper the one erased? Does the model still stand?
    let cases = [
        (true, true, false),
        (true, false, false),
        (false, false, false),
        (false, true, true),
    ];
    for (keeper_is_parent, erase_keeper, model_stands) in cases {
        let mut vault = open();
        let [keeper, last] = keeper_and_parent(&mut vault);
        let answer = vault.set(None, PARENT_ERASE_TAKES_IT, Value::Bool(true));
        vault.done_or_confirmed(answer, &setting::SET);
        let id = keep(&mut vault, &keeper, &last, keeper_is_parent, &sheet());
        assert_stands_only_in(&mut vault, &sheet(), Some(kinds::DECISION));
        let erased = if erase_keeper { &keeper } else { &last };
        erase_with_the_pack_off(&mut vault, erased);
        assert_stands_only_in(&mut vault, &sheet(), None);
        let snapshot = vault.host().gate().store_snapshot();
        assert_eq!(snapshot.get(&kept_key(id)).is_some(), model_stands);
    }
}

#[test]
fn a_pending_statement_leaves_the_store_with_its_draft() {
    let mut vault = open();
    let [keeper, parent] = keeper_and_parent(&mut vault);
    let args = with(Some(sheet()), vec![parent.person.0], b"pending");
    let pending: Reply = vault.done_by(Some(keeper.key), verbs::PROPOSE, &args, home());
    assert_eq!(pending.state, ReplyState::Proposed);
    assert_stands_only_in(&mut vault, &sheet(), Some(kinds::DRAFT));
    erase_with_the_pack_off(&mut vault, &keeper);
    assert_stands_only_in(&mut vault, &sheet(), None);
}

/// The core as one direct act of `writer` meets it, over a real snapshot. It counts staged files.
struct OneAct {
    writer: Writer,
    staged: Cell<usize>,
}

impl CoreCalls for OneAct {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        unreachable!()
    }

    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        unreachable!()
    }

    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        unreachable!()
    }

    fn act_random(&self) -> Result<[u8; 32], Refusal> {
        Ok([7; 32])
    }

    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        self.staged.set(self.staged.get() + 1);
        Ok(BlobHash::of(bytes))
    }

    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!()
    }

    fn memory(&self) -> &dyn MemoryCalls {
        self
    }
}

impl MemoryCalls for OneAct {
    fn put_record(
        &self,
        _: &dyn View,
        _: &KindDecl,
        _: &WriteContext,
        _: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        unreachable!()
    }

    fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
        unreachable!()
    }

    fn put_table_row(
        &self,
        _: &dyn View,
        _: &KindDecl,
        _: &WriteContext,
        row: Draft,
        _: &[RowKey],
    ) -> Result<Batch, Refusal> {
        Ok(Batch::new().put(row))
    }

    fn writer(&self) -> Option<Writer> {
        Some(self.writer)
    }

    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        view.get(key)
    }

    fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
        unreachable!()
    }

    fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
        unreachable!()
    }
}
