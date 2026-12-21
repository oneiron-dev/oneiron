//! `pack.list_verbs` lists each verb's act class and whether it spends, taken only
//! from the declaration in force: a write's class, no class for a read, and
//! `spends` exactly when the declaration carries a money quote. Both routes that
//! build the list (the Gate's `verbs_here` and the no-Gate body) agree on the
//! two new fields whatever Grant or place the list is asked under.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::checkin::classes;
use core_decls::grant::Holder;
use core_decls::setting::Loss;
use core_gate::core_body::part_a::pack::{self, LIST_VERBS, Nothing, VerbListed};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::{CallAnswer, CallId, CallReq, Gate, Times};
use core_gate_read::types::CoreFacts;
use core_pack_api::{
    Access, ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, MoneyOut, PayerLine, Pin, Quote, Undo, VerbDecl, Version,
};
use core_people::PersonId;
use core_rows::scope::{Moment, Place, ScopeValue};
use core_rows::store::View;
use core_scope::ParentChain;
use core_secret::Keystore;
use std::collections::BTreeMap;
use std::sync::Arc;

const PROBE: Name = Name::new("probe");
const EFFECT: Name = Name::new("probe.keep");
const FORM_IN: Name = Name::new("probe.args");
const FORM_OUT: Name = Name::new("probe.answer");
const READ_FREE: Name = Name::new("probe.read_free");
const READ_SPENDS: Name = Name::new("probe.read_spends");
const WRITE_FREE: Name = Name::new("probe.write_free");
const WRITE_SPENDS: Name = Name::new("probe.write_spends");

fn at(ms: u64) -> Times {
    Times {
        recording: Moment(ms),
        authority: Moment(ms),
    }
}

fn money() -> MoneyOut {
    MoneyOut {
        quote: Quote::Input {
            unit: Name::new("probe.credit"),
        },
        payer: PayerLine::Input,
    }
}

fn probe_decl() -> Declaration {
    let mut verbs: Vec<VerbDecl> = Vec::new();
    for class in classes::ALL {
        let leaf = class.as_str().rsplit('.').next().expect("a class leaf");
        let name = Name::parse(&format!("probe.{leaf}")).expect("a probe verb name");
        let mut verb = VerbDecl::write(
            name,
            FORM_IN,
            FORM_OUT,
            class.clone(),
            Undo::Unstated,
            &[EFFECT],
        );
        if *class == classes::STANDING_GRANT_WORK {
            verb.callers = Callers::CoreOnly;
        }
        verbs.push(verb);
    }
    let mut read_spends = VerbDecl::read(READ_SPENDS, FORM_IN, FORM_OUT);
    read_spends.losses = vec![Loss::MoneyLeaving];
    read_spends.money = Some(money());
    let mut write_spends = VerbDecl::write(
        WRITE_SPENDS,
        FORM_IN,
        FORM_OUT,
        classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &[EFFECT],
    );
    write_spends.losses = vec![Loss::MoneyLeaving];
    write_spends.money = Some(money());
    verbs.extend([
        VerbDecl::read(READ_FREE, FORM_IN, FORM_OUT),
        read_spends,
        VerbDecl::write(
            WRITE_FREE,
            FORM_IN,
            FORM_OUT,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[EFFECT],
        ),
        write_spends,
    ]);
    let mut decl = Declaration::new(PROBE, Version::new(1, 0, 0));
    decl.body = BodyForm::Compiled;
    decl.effects = vec![EffectDecl {
        name: EFFECT,
        guarded: false,
    }];
    decl.verbs = verbs;
    decl
}

struct ProbeBody(Pin);

impl CompiledBody for ProbeBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        _name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        _core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        Ok(Answer::default())
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn open(decl: &Declaration) -> Gate {
    let bodies: Vec<Arc<dyn CompiledBody + Send + Sync>> = vec![Arc::new(ProbeBody(decl.pin()))];
    OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(1000))
        .compiled(vec![decl.clone()])
        .bodies(bodies)
        .start(Start::OwnersKey)
        .first_person("Owner")
        .open()
        .expect("the gate opens")
}

fn call(gate: &mut Gate, ms: u64, verb: Name, args: Vec<u8>) -> Vec<u8> {
    let call = CallId::of(&[verb.as_str().as_bytes(), &ms.to_le_bytes()]);
    let req = CallReq {
        call,
        verb,
        input: ActInput {
            args,
            ..ActInput::default()
        }
        .encode(),
        presented: gate
            .present_signing_key(call, at(ms))
            .expect("the owner presents"),
        for_whom: None,
        place: vault_place(),
    };
    match gate.call(req, at(ms)) {
        CallAnswer::Done { output, .. } => output,
        other => panic!("expected a completed call, got {other:?}"),
    }
}

fn listed_through_gate(gate: &mut Gate, ms: u64) -> Vec<VerbListed> {
    let args = postcard::to_allocvec(&Nothing).expect("the empty input encodes");
    postcard::from_bytes(&call(gate, ms, LIST_VERBS, args)).expect("the listing decodes")
}

fn context(actor: PersonId, place: Place, ms: u64) -> ActContext {
    let holder = Holder::person(actor);
    ActContext {
        actor: holder,
        for_whom: holder,
        place,
        settings: Default::default(),
        at: Moment(ms),
        act: Id::of(
            Purpose::new("test.list_verbs_class_and_spends"),
            &[&ms.to_le_bytes()],
        ),
        scope: ScopeValue::nothing(actor.0, Moment(ms)),
    }
}

fn listed_here(gate: &Gate, actor: PersonId, place: Place, granted: bool) -> Vec<VerbListed> {
    let times = at(2000);
    let view = gate.store.snapshot();
    let facts = CoreFacts {
        folded: &gate.folded,
        tables: &gate.tables,
        machine: gate.machine,
        copy: gate.copy,
        times,
        signer: None,
        large_bytes_of: &|key| view.blobs_of_row(key),
        called_by: None,
        parent_fields: &[],
        children_in_vault: &|key, field| core_memory::children_of(&view, key, field),
        owner_access_of: &|| core_decls::grant::OwnerAccess::Closed,
    };
    let cx = context(actor, place, 2000);
    let chain = ParentChain::alone(place);
    let openings = pack::Openings::at(&view, &facts, &cx, &chain, true, true);
    pack::verbs_here(
        &gate.verbs,
        |_| granted,
        |_| pack::NotHereListed::no_body(),
        &openings,
    )
}

fn listed_direct(gate: &Gate, actor: PersonId) -> Vec<VerbListed> {
    let verb = core_gate::core_body::all()
        .into_iter()
        .find(|v| v.decl.name == LIST_VERBS)
        .expect("pack.list_verbs is a core verb");
    let times = at(2100);
    let view = gate.store.snapshot();
    let facts = CoreFacts {
        folded: &gate.folded,
        tables: &gate.tables,
        machine: gate.machine,
        copy: gate.copy,
        times,
        signer: None,
        large_bytes_of: &|key| view.blobs_of_row(key),
        called_by: None,
        parent_fields: &[],
        children_in_vault: &|key, field| core_memory::children_of(&view, key, field),
        owner_access_of: &|| core_decls::grant::OwnerAccess::Closed,
    };
    let cx = context(actor, vault_place(), 2100);
    let input = ActInput {
        args: postcard::to_allocvec(&Nothing).expect("the empty input encodes"),
        ..ActInput::default()
    }
    .encode();
    let answer = (verb.run)(&cx, &view, &input, &facts).expect("the direct body answers");
    postcard::from_bytes(&answer.output).expect("the direct listing decodes")
}

fn expected_class(decl: &VerbDecl) -> Option<Name> {
    match &decl.access {
        Access::Write { class, .. } => Some(class.clone()),
        Access::Read => None,
    }
}

fn check(listed: &[VerbListed], decls: &BTreeMap<Name, VerbDecl>) {
    assert_eq!(listed.len(), decls.len(), "one listing per verb in force");
    let order: Vec<Name> = decls.keys().cloned().collect();
    assert_eq!(
        listed.iter().map(|v| v.name.clone()).collect::<Vec<_>>(),
        order,
        "the listing keeps the table order"
    );
    for verb in listed {
        let decl = decls.get(&verb.name).expect("the listed verb is declared");
        assert_eq!(verb.class, expected_class(decl), "class of {}", verb.name);
        assert_eq!(verb.spends, decl.money.is_some(), "spends of {}", verb.name);
        assert_eq!(verb.writes, decl.is_write(), "writes of {}", verb.name);
        assert_eq!(
            verb.writes,
            verb.class.is_some(),
            "only a write has a class: {}",
            verb.name
        );
    }
}

fn by_name(listed: &[VerbListed]) -> BTreeMap<Name, &VerbListed> {
    listed.iter().map(|v| (v.name.clone(), v)).collect()
}

#[test]
fn list_verbs_class_and_spends() {
    let decl = probe_decl();
    let mut gate = open(&decl);
    call(&mut gate, 1100, core_pack::verbs::INSTALL, decl.encode());

    let through_gate = listed_through_gate(&mut gate, 1200);
    let owner = gate.first_person().expect("the first person");
    let elsewhere = Place::whole_world(Id::of(
        Purpose::new("test.list_verbs_class_and_spends"),
        &[b"elsewhere"],
    ));
    let here_granted = listed_here(&gate, owner, vault_place(), true);
    let here_ungranted = listed_here(&gate, owner, elsewhere, false);
    let direct = listed_direct(&gate, owner);

    // Each route against the declarations that route reads.
    let table_decls: BTreeMap<Name, VerbDecl> = gate
        .verbs
        .iter()
        .map(|row| (row.entry.decl.name.clone(), row.entry.decl.clone()))
        .collect();
    check(&through_gate, &table_decls);
    check(&here_granted, &table_decls);
    check(&here_ungranted, &table_decls);
    let direct_decls: BTreeMap<Name, VerbDecl> = gate
        .tables
        .verbs
        .iter()
        .map(|d| (d.what.decl.name.clone(), d.what.decl.clone()))
        .collect();
    check(&direct, &direct_decls);

    // Every act class in use, on the probe pack beside the core verbs.
    let listed = by_name(&through_gate);
    for class in classes::ALL {
        let leaf = class.as_str().rsplit('.').next().expect("a class leaf");
        let name = Name::parse(&format!("probe.{leaf}")).expect("a probe verb name");
        let verb = listed
            .get(&name)
            .unwrap_or_else(|| panic!("{name} is listed"));
        assert_eq!(verb.class, Some(class.clone()), "class of {name}");
        assert!(verb.writes, "{name} writes");
        assert_eq!(verb.owner, PROBE, "owner of {name}");
    }

    // Spending and read controls, each of the four combinations.
    let read_free = listed.get(&READ_FREE).expect("the free read is listed");
    assert_eq!(
        (read_free.class.clone(), read_free.writes, read_free.spends),
        (None, false, false)
    );
    let read_spends = listed
        .get(&READ_SPENDS)
        .expect("the spending read is listed");
    assert_eq!(
        (
            read_spends.class.clone(),
            read_spends.writes,
            read_spends.spends
        ),
        (None, false, true)
    );
    let write_free = listed.get(&WRITE_FREE).expect("the free write is listed");
    assert_eq!(
        (
            write_free.class.clone(),
            write_free.writes,
            write_free.spends
        ),
        (Some(classes::REVERSIBLE_WORK), true, false)
    );
    let write_spends = listed
        .get(&WRITE_SPENDS)
        .expect("the spending write is listed");
    assert_eq!(
        (
            write_spends.class.clone(),
            write_spends.writes,
            write_spends.spends
        ),
        (Some(classes::REVERSIBLE_WORK), true, true)
    );

    // No Grant and no place enters the two fields: the granted and ungranted
    // listings at different places differ only in `granted`.
    assert_eq!(here_granted.len(), here_ungranted.len());
    for (granted, ungranted) in here_granted.iter().zip(&here_ungranted) {
        assert_eq!(granted.name, ungranted.name);
        assert_eq!(granted.class, ungranted.class, "class of {}", granted.name);
        assert_eq!(
            granted.spends, ungranted.spends,
            "spends of {}",
            granted.name
        );
        assert_eq!(
            granted.opening, ungranted.opening,
            "opening of {}",
            granted.name
        );
        assert_eq!(
            granted.not_here, ungranted.not_here,
            "not_here of {}",
            granted.name
        );
        assert!(
            granted.granted && !ungranted.granted,
            "the closure alone moves granted"
        );
    }

    // The Gate's own listing agrees with `verbs_here` on everything but the
    // Gate-judged `granted`, and the direct body keeps its bench defaults.
    let direct_by_name = by_name(&direct);
    for (gate_verb, here_verb) in through_gate.iter().zip(&here_granted) {
        assert_eq!(gate_verb.name, here_verb.name);
        assert_eq!(
            gate_verb.class, here_verb.class,
            "class of {}",
            gate_verb.name
        );
        assert_eq!(
            gate_verb.spends, here_verb.spends,
            "spends of {}",
            gate_verb.name
        );
        assert_eq!(
            gate_verb.opening, here_verb.opening,
            "opening of {}",
            gate_verb.name
        );
        assert_eq!(
            gate_verb.not_here, here_verb.not_here,
            "not_here of {}",
            gate_verb.name
        );
        let direct_verb = direct_by_name
            .get(&gate_verb.name)
            .expect("the direct listing names it");
        assert_eq!(
            direct_verb.class, gate_verb.class,
            "direct class of {}",
            gate_verb.name
        );
        assert_eq!(
            direct_verb.spends, gate_verb.spends,
            "direct spends of {}",
            gate_verb.name
        );
        assert!(
            direct_verb.granted,
            "the bench default grants {}",
            gate_verb.name
        );
        assert_eq!(
            direct_verb.not_here, None,
            "the bench default is here: {}",
            gate_verb.name
        );
    }
    assert_eq!(
        direct.iter().map(|v| v.name.clone()).collect::<Vec<_>>(),
        through_gate
            .iter()
            .map(|v| v.name.clone())
            .collect::<Vec<_>>(),
        "both constructors keep the same order"
    );
}
