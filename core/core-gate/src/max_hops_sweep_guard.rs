#![cfg(test)]

use crate::call::nested::tests::{admitted, core_facts};
use crate::call::owner_access::is_already_open;
use crate::call::required_power::{JudgePowerOutcome, judge_power_for_flight};
use crate::call::run_cut::ceiling::live_grant_covers;
use crate::call::tests::{
    at, done, encode, held_of, refused,
    rooted::{Device, Vault, model_roles_declaration, open_args},
};
use crate::call::{read_held, resume_held};
use crate::core_body::part_a::schedule::{self as schedule_verbs, ArmJob};
use crate::core_body::part_a::scope::{self as scope_verbs, ThreadAdd};
use crate::core_body::part_a::setting as setting_verbs;
use crate::core_body::part_b::act_switch::{self, WhoMayAnswer, WhoMayArgs};
use crate::core_body::part_b::checkin::{ANSWER, AnswerArgs, OPEN_ASKS, OpenAskSeen};
use crate::core_body::part_b::opening_request::OpeningOutcome;
use crate::core_body::part_b::people as people_verbs;
use crate::core_body::part_b::secret::{
    self as secret_verbs, PutArgs as SecretPutArgs, SecretList,
};
use crate::judge;
use crate::open::{OpenArgs, vault_place};
use crate::tick::TickBudget;
use crate::tick::due::armer_holds_for_test;
use crate::types::{CallAnswer, CallId, ReceiptId};
use crate::view::{BodyOf, NarrowedView, Reader};
use crate::walk::verbs::verbs;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{ProofKind as CheckinProofKind, Reply, RungKind};
use core_decls::grant::keys::MAX_HOPS;
use core_decls::grant::{GrantKind, Holder, act_power_name, powers, roles};
use core_decls::schedule::{ArmBy, JobDecl, JobPlace, When};
use core_decls::setting::{
    CompareRule, KEY_MODEL_ROLES, KeyDecl, Loss, PlaceKind, SeatSlotChange, SeatSlotWrite,
    SettingPlace, Slot, SlotValue, Value, WriteMode,
};
use core_gate_read::opening::{OpeningPreview, OpeningRequest, REQUEST_OPENING};
use core_gate_read::setting_authority::{SetGrantVerdict, SettingAuthority};
use core_grant::fold::Give;
use core_grant::rows::{GrantRow, KIND_GRANT, TABLE_GRANT, part_from_rows};
use core_grant::{
    ActPowerContext, ActPowerQuery, ActPowerRoute, AgentReach, Giver, Grant, GrantId, GrantState,
    Reach,
};
use core_pack_api::gate_facts::{self, HoldsPowerAnswer, HoldsPowerRequest};
use core_pack_api::{
    ActContext, ActInput, ActPowerDecl, Answer, BodyForm, Declaration, EffectDecl, PortAnswer,
    PortCall, Undo, VerbDecl, Version, read_input,
};
use core_people::acts::BindCompanionArgs;
use core_people::{PersonId, PersonKind};
use core_project::moves::NewCard;
use core_project::{ProjectId, Slice};
use core_rows::scope::{Axis, Location, Moment, Place, ScopeValue};
use core_rows::store::{Batch, Change, Draft, KindDecl, RowKey, Shape, Stamp, View};
use core_schedule::{ArmedBy, DueItem, DueKey, Trigger, Verdict as DueVerdict};
use core_scope::log::History;
use core_secret::broker::{Binding as SecretBinding, Destination, Placement};
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use proofs_host::openings::{at as frame_at, plain};
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const RAW_JUDGES: &[&str] = &[
    "core_grant::judge",
    "core_grant::judge_with",
    "core_grant::judge_all",
    "core_grant::judge_all_with",
    "core_grant::judge_under",
    "core_grant::judge::judge_under",
    "core_grant::judge_act_power",
    "core_grant::judge_own_data",
    ".act_power_at",
];

// A file can declare production items after inline tests. Walk token groups, including
// macro bodies, without interpreting comment text or literals as Rust.
#[derive(Default)]
struct Source {
    hits: Vec<(usize, &'static str)>,
    children: Vec<(PathBuf, bool)>,
    defines_forms: bool,
    uses_live_judge: bool,
}

impl Source {
    fn parse(file: &Path, code: &str) -> Self {
        let stream = code
            .parse()
            .unwrap_or_else(|err| panic!("{}: {err}", file.display()));
        let parent = file.parent().unwrap();
        let dir = match file.file_stem().and_then(|name| name.to_str()) {
            Some("lib" | "main" | "mod") => parent.to_owned(),
            _ => file.with_extension(""),
        };
        let mut source = Self::default();
        source.scan(stream, &dir, parent, false);
        source
    }

    fn scan(&mut self, stream: TokenStream, dir: &Path, path_dir: &Path, mut tests: bool) {
        use TokenTree::{Group, Ident, Punct};
        let mut tokens = stream.into_iter().peekable();
        let mut only_test = false;
        let mut explicit: Option<PathBuf> = None;
        let mut path = String::new();
        while let Some(token) = tokens.next() {
            let test = tests || only_test;
            match token {
                Punct(p) if p.as_char() == '#' => {
                    let inner = tokens
                        .next_if(|t| matches!(t, Punct(p) if p.as_char() == '!'))
                        .is_some();
                    if let Some(Group(g)) = tokens
                        .next_if(|t| matches!(t, Group(g) if g.delimiter() == Delimiter::Bracket))
                    {
                        let attr = g.stream().to_string();
                        if attr.replace(' ', "") == "cfg(test)" {
                            if inner {
                                tests = true;
                            } else {
                                only_test = true;
                            }
                        } else if let Some(value) = attr.strip_prefix("path = ") {
                            if let Some((_, rest)) = value.split_once('"')
                                && let Some((name, _)) = rest.rsplit_once('"')
                            {
                                explicit = Some(path_dir.join(name));
                            }
                        }
                    }
                }
                Ident(id) if id == "mod" && matches!(tokens.peek(), Some(Ident(_))) => {
                    let Some(Ident(name)) = tokens.next() else {
                        unreachable!()
                    };
                    let base = dir.join(name.to_string());
                    match tokens.next() {
                        Some(Punct(p)) if p.as_char() == ';' => {
                            let child = explicit.take().unwrap_or_else(|| {
                                let file = base.with_extension("rs");
                                if file.is_file() {
                                    file
                                } else {
                                    base.join("mod.rs")
                                }
                            });
                            if let Ok(file) = child.canonicalize() {
                                self.children.push((file, test));
                            }
                        }
                        Some(Group(g)) => {
                            let base = explicit.take().unwrap_or(base);
                            self.scan(g.stream(), &base, &base, test);
                        }
                        _ => {}
                    }
                    only_test = false;
                }
                Ident(id) if !test => {
                    let calling = matches!(tokens.peek(), Some(Group(g)) if g.delimiter() == Delimiter::Parenthesis);
                    self.defines_forms |= path == "fn" && id == "forms" && calling;
                    if !path.ends_with([':', '.']) {
                        path.clear();
                    }
                    let name = id.to_string();
                    let name = name.trim_start_matches("r#");
                    path.push_str(name);
                    if calling {
                        let raw = match name {
                            "ordinary_answer_power" => Some("ordinary_answer_power"),
                            "holders_of_ordinary_answer_power" => {
                                Some("holders_of_ordinary_answer_power")
                            }
                            "judge_act_power_with_max_hops_folded" => {
                                self.uses_live_judge = true;
                                None
                            }
                            _ => RAW_JUDGES
                                .iter()
                                .copied()
                                .find(|suffix| path.ends_with(suffix)),
                        };
                        if let Some(raw) = raw {
                            self.hits.push((id.span().start().line, raw));
                        }
                    }
                    continue;
                }
                Punct(p) if matches!(p.as_char(), ':' | '.') => {
                    path.push(p.as_char());
                    continue;
                }
                Group(g) => {
                    self.scan(g.stream(), dir, path_dir, test);
                    if g.delimiter() == Delimiter::Brace {
                        only_test = false;
                        explicit = None;
                    }
                }
                Punct(p) if p.as_char() == ';' => {
                    only_test = false;
                    explicit = None;
                }
                _ => {}
            }
            path.clear();
        }
    }
}

fn collect_sources(dir: &Path, sources: &mut BTreeMap<PathBuf, Source>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let file = entry.unwrap().path();
        if file.is_dir() {
            collect_sources(&file, sources);
        } else if file.extension().is_some_and(|ext| ext == "rs") {
            let src = Source::parse(&file, &std::fs::read_to_string(&file).unwrap());
            sources.insert(file, src);
        }
    }
}

#[test]
fn max_hops_sweep_guard_no_raw_live_grant_judge_calls() {
    let synthetic = r##"
fn before_test() {}
#[cfg(test)]
mod embedded {
    fn ignored() {
        let _ = core_grant::judge_with();
        let _ = "brace } inside string";
    }
}
fn after_test_prod() {
    let _ = ordinary_answer_power_live();
    let _ = holders_of_ordinary_answer_power_live();
    let _ = core_grant::judge_with();
    let _ = judge::ordinary_answer_power();
    let _ = r#"core_grant::judge("#;
    /* core_grant::judge_under(); */
    call!(core_grant :: judge_all
        ());
}
"##;
    let source = Source::parse(Path::new("lib.rs"), synthetic);
    assert_eq!(
        source.hits,
        [
            (13, "core_grant::judge_with"),
            (14, "ordinary_answer_power"),
            (17, "core_grant::judge_all"),
        ]
    );
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let mut sources = BTreeMap::new();
    for name in ["core-gate-read", "core-gate", "core-gate-bodies"] {
        collect_sources(&root.join("core").join(name).join("src"), &mut sources);
    }
    assert!(
        sources.len() > 50,
        "only found {} Rust sources",
        sources.len()
    );
    let mut reachable = BTreeSet::new();
    let mut pending: Vec<_> = sources
        .keys()
        .filter(|file| file.ends_with("lib.rs"))
        .map(|file| (file, false))
        .collect();
    while let Some((file, test)) = pending.pop() {
        if reachable.insert((file, test))
            && let Some(src) = sources.get(file)
        {
            pending.extend(
                src.children
                    .iter()
                    .map(|(child, only_test)| (child, test || *only_test)),
            );
        }
    }

    let gate = root.join("core/core-gate/src");
    let runner = gate.join("call/nested/runner.rs");
    let tests = gate.join("call/nested/runner_tests.rs");
    assert!(reachable.contains(&(&runner, false)));
    assert!(
        reachable.contains(&(&tests, true)),
        "follow #[path] modules in cfg(test)"
    );
    let mut violations = Vec::new();
    let mut checked_types = false;
    let mut checked_forms = false;
    for (file, source) in &sources {
        // A module can be loaded from both a test and a production parent.
        if reachable.contains(&(file, true)) && !reachable.contains(&(file, false)) {
            continue;
        }
        let rel = file
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let allowed: &[&str] = match rel.as_str() {
            "core/core-gate-read/src/judge.rs" => continue,
            // Historical log replay may bypass the live judge.
            "core/core-gate-read/src/folded.rs" => {
                &["core_grant::judge_act_power", ".act_power_at"]
            }
            "core/core-gate-read/src/fold.rs" => &[".act_power_at"],
            "core/core-gate-read/src/fold/once_yes.rs" => &["ordinary_answer_power"],
            "core/core-gate-read/src/types.rs" => {
                checked_types = true;
                assert!(
                    source.uses_live_judge,
                    "CoreFacts must use the live max-hops judge"
                );
                assert!(
                    source.hits.len() <= 1,
                    "only the historical branch may bypass it: {:?}",
                    source.hits
                );
                &[".act_power_at"]
            }
            "core/core-gate/src/call/nested/model_reads.rs" => &["core_grant::judge_own_data"],
            "core/core-gate-bodies/src/core_body/grant.rs" => {
                checked_forms = source.defines_forms;
                &[]
            }
            _ => &[],
        };
        for (line, raw) in &source.hits {
            if !allowed.contains(raw) {
                violations.push(format!("{rel}:{line}: disallowed {raw}"));
            }
        }
    }
    assert!(
        checked_types && checked_forms,
        "scan must reach types.rs and fn forms after the tests in grant.rs"
    );
    assert!(
        violations.is_empty(),
        "raw live Grant judge calls:\n{}",
        violations.join("\n")
    );
}

const SWEEP_PURPOSE: Purpose = Purpose::new("test.max_hops_sweep_guard");
const PROBE_PACK: Name = Name::new("mh_probe");
const MH_WORK: Name = Name::new("mh_probe.do_work");
const MH_GUARDED: Name = Name::new("mh_probe.do_guarded");
const MH_ACT_OP: Name = Name::new("mh_probe.act_op");
const MH_CHECK_HOLDS: Name = Name::new("mh_probe.check_holds");
const MH_READ_FACT: Name = Name::new("mh_probe.read_fact");
const MH_EFF_WORK: Name = Name::new("mh_probe.work");
const MH_ITEM_KIND: Name = Name::new("mh_probe.item");
const MH_FORM: Name = Name::new("mh_probe.form");
const MH_JOB: Name = Name::new("mh_probe.job");
const MH_NORMAL_KEY: Name = Name::new("mh_probe.normal_key");

fn mh_act_branch_power() -> Name {
    act_power_name(MH_ACT_OP.as_str()).expect("act power name")
}

fn probe_declaration() -> Declaration {
    let mut d = Declaration::new(PROBE_PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(MH_ITEM_KIND, MH_ITEM_KIND, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: MH_EFF_WORK,
        guarded: false,
    }];
    d.keys = vec![
        KeyDecl::new(
            MH_NORMAL_KEY,
            Value::Text("default".into()),
            Value::Text("strict".into()),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project]),
    ];
    let mut job = JobDecl::new(MH_JOB, When::PerArming);
    job.arm_by = ArmBy::Power(MH_WORK);
    job.place = JobPlace::Subject;
    d.jobs = vec![job];
    d.act_powers = vec![ActPowerDecl::shut(MH_ACT_OP, Loss::SecretLeaving)];
    let write = |verb, class| {
        VerbDecl::write(
            verb,
            MH_FORM,
            MH_FORM,
            class,
            Undo::Unstated,
            &[MH_EFF_WORK],
        )
    };
    d.verbs = vec![
        write(MH_WORK, core_checkin::classes::REVERSIBLE_WORK),
        write(MH_GUARDED, core_checkin::classes::DELETE_ITEMS),
        VerbDecl::read(MH_ACT_OP, MH_FORM, MH_FORM),
        VerbDecl::read(MH_READ_FACT, MH_FORM, MH_FORM),
        VerbDecl::read(MH_CHECK_HOLDS, MH_FORM, MH_FORM)
            .calling(gate_facts::PORT, gate_facts::HOLDS_POWER),
        write(MH_JOB, core_checkin::classes::REVERSIBLE_WORK),
    ];
    d
}

struct Sweep {
    vault: Vault,
    work_runs: Arc<AtomicUsize>,
}

impl Sweep {
    fn open() -> Self {
        let probe = probe_declaration();
        let work_runs = Arc::new(AtomicUsize::new(0));
        let counter = work_runs.clone();
        let declared = probe.verbs.clone();
        let body = verbs(probe.pin(), move |call| {
            let verb = declared.iter().find(|v| v.name == *call.verb).unwrap();
            let frame = read_input(verb, &call.context.place, call.input)?;
            if *call.verb == MH_WORK || *call.verb == MH_GUARDED {
                counter.fetch_add(1, Ordering::SeqCst);
            }
            let output = if *call.verb == MH_CHECK_HOLDS {
                let req: HoldsPowerRequest = postcard::from_bytes(&frame.args).unwrap();
                let port = PortCall::new(gate_facts::PORT, gate_facts::HOLDS_POWER);
                match call.core.call_port(&port, &req.encode(), None) {
                    PortAnswer::Answered(b) => b,
                    PortAnswer::Refused(r) => return Err(r),
                    other => panic!("unexpected port answer: {other:?}"),
                }
            } else {
                encode(&true)
            };
            Ok(Answer {
                output,
                ..Answer::default()
            })
        });
        let mut vault = Vault::installed(OpenArgs {
            times: at(10_000),
            ..open_args(vec![probe, model_roles_declaration()], vec![Arc::new(body)])
        });

        // Enable a project override in this vault without changing the shipped declaration.
        let core_verbs: Vec<_> = crate::core_body::all()
            .into_iter()
            .map(|v| v.decl)
            .collect();
        let mut core = crate::tables::core_declaration(&core_verbs);
        let limit = core.keys.iter_mut().find(|k| k.name == MAX_HOPS).unwrap();
        limit.places = vec![PlaceKind::Vault, PlaceKind::Project];
        vault.gate.tables =
            Arc::new(crate::tables::put_together(&core, &vault.gate.compiled).unwrap());
        let mut sweep = Self { vault, work_runs };
        sweep.refresh_folded();
        sweep
    }

    fn apply_batch(&mut self, batch: Batch, tag: &str) {
        let times = self.vault.next_time();
        let stamp = Stamp {
            who: self.vault.owner.0,
            when: times.recording,
            basis: Id::of(
                SWEEP_PURPOSE,
                &[tag.as_bytes(), &self.vault.seq.to_le_bytes()],
            ),
            machine: self.vault.gate.machine,
        };
        self.vault
            .gate
            .writer
            .handle
            .apply(Change::from_batch(batch, &stamp))
            .unwrap();
        self.refresh_folded();
    }

    fn refresh_folded(&mut self) {
        let gate = &mut self.vault.gate;
        let snap = gate.store.snapshot();
        let f = Arc::make_mut(&mut gate.folded);
        f.store_seq = snap.seq();
        f.refresh_role_table(&snap, &gate.tables.keys);
    }

    fn project(
        &mut self,
        name: &str,
        parent: Option<ProjectId>,
        seated: bool,
    ) -> (ProjectId, Place) {
        let owner = self.vault.owner;
        let parent = parent.unwrap_or_else(|| {
            core_project::read::root_project(&self.vault.gate.store.snapshot()).unwrap()
        });
        let card = NewCard {
            name: name.into(),
            goal: None,
            lead: seated.then_some(owner),
            board: seated.then_some(owner).into_iter().collect(),
            members: vec![owner],
            parents: vec![parent],
            world: vault_place().world,
            slice: Slice::default(),
        };
        let project = self.vault.start_project(card);
        let row = core_project::read_in_force(&self.vault.gate.store.snapshot(), project).unwrap();
        (project, row.place)
    }

    fn give(&mut self, person: PersonId, role: Option<Name>, powers: &[Name]) -> GrantId {
        self.vault.issue_grant(Give::new(
            Holder::person(person),
            role,
            powers.iter().cloned().collect(),
            Reach::Vault,
            GrantKind::Ordinary,
        ))
    }

    // Seed an already-standing delegation before changing the live hop limit.
    fn delegate(
        &mut self,
        giver: PersonId,
        parent: GrantId,
        person: PersonId,
        role: Option<Name>,
        powers: &[Name],
    ) -> GrantId {
        let id = GrantId::of(&[b"delegate", &person.0.to_stored()]);
        let grant = Grant::new(
            id,
            Holder::person(person),
            role,
            powers.iter().cloned().collect(),
            Reach::Vault,
            Giver::Person(giver),
            Some(parent),
            GrantKind::Delegate {
                ends: Moment(self.vault.seq + 10_000_000),
            },
        );
        let row = Draft::of(
            RowKey::by_id(TABLE_GRANT, id.0),
            KIND_GRANT,
            vault_place(),
            &GrantRow::vault(grant, GrantState::Standing),
        );
        let gate = &self.vault.gate;
        let batch = core_grant::rows::rewrite_rows(
            &gate.store.snapshot(),
            &gate.folded.grant,
            &vault_place(),
        );
        self.apply_batch(batch.put(row), "delegate-row");
        let gate = &mut self.vault.gate;
        let (part, unreadable) = part_from_rows(&gate.store.snapshot());
        assert!(unreadable.is_empty(), "{unreadable:?}");
        for (old, state) in gate.folded.grant.all() {
            assert_eq!(part.grant(&old.id), Some((old, state)));
        }
        Arc::make_mut(&mut gate.folded).grant = part.into();
        self.refresh_folded();
        id
    }

    fn limit(&mut self, place: SettingPlace, change: Limit) {
        let (target, chain) = match place {
            SettingPlace::Vault => (vault_place(), core_scope::ParentChain::default()),
            SettingPlace::Project(pid) => {
                let snap = self.vault.gate.store.snapshot();
                let project = ProjectId(pid);
                (
                    core_project::read_in_force(&snap, project).unwrap().place,
                    core_project::parent_chain(&snap, project).unwrap(),
                )
            }
            other => panic!("unexpected limit location: {other:?}"),
        };
        let mode = if matches!(change, Pin(_)) {
            WriteMode::Pin
        } else {
            WriteMode::Value
        };
        let key = MAX_HOPS;
        let value = match change {
            Set(n) | Pin(n) => {
                let slot = SlotValue {
                    key: key.clone(),
                    place,
                    value: Value::Int(n),
                };
                self.vault
                    .settle_at(setting_verbs::SET, &slot.with_mode(mode), target);
                Some(Value::Int(n))
            }
            Clear => {
                let slot = Slot {
                    key: key.clone(),
                    place,
                };
                self.vault
                    .settle_at(setting_verbs::CLEAR, &slot.with_mode(mode), target);
                None
            }
        };
        let gate = &self.vault.gate;
        let keys = &gate.tables.keys;
        let slot = core_setting::SlotId { key, place };
        let settings = &gate.folded.setting;
        let rev = match mode {
            WriteMode::Pin => settings.pin_revision(&slot, keys),
            WriteMode::Value => settings.slot_revision(&slot, keys),
        }
        .expect("signed max_hops revision");
        assert!(!rev.heads.is_empty());
        assert_eq!(rev.value, value);
        let expected = match (change, place) {
            (Set(n) | Pin(n), _) => n.max(0) as usize,
            (Clear, SettingPlace::Vault) => keys
                .get(&MAX_HOPS)
                .unwrap()
                .default
                .as_int()
                .unwrap()
                .max(0) as usize,
            (Clear, SettingPlace::Project(pid)) => {
                let mut parent = chain.clone();
                parent
                    .ancestors
                    .retain(|(_, p)| p.project != Axis::One(pid));
                gate.folded.max_hops_in_force(keys, &parent)
            }
            _ => unreachable!(),
        };
        assert_eq!(
            gate.folded.max_hops_in_force(keys, &chain),
            expected,
            "{place:?} {change:?}"
        );
    }

    fn core(
        &mut self,
        verb: Name,
        who: PersonId,
        place: Place,
        input: ActInput,
    ) -> Result<Vec<u8>, Refusal> {
        let times = self.vault.next_time();
        let gate = &self.vault.gate;
        let read = gate.read_state(times);
        let actor = Holder::person(who);
        let view = NarrowedView::new(
            &read,
            BodyOf::Core,
            Reader::Everything {
                reader: self.vault.owner.0,
                at: times.recording,
            },
            Vec::new(),
        );
        let cx = ActContext {
            actor,
            for_whom: actor,
            place,
            settings: BTreeMap::new(),
            at: times.recording,
            act: Id::of(SWEEP_PURPOSE, &[b"body", &self.vault.seq.to_le_bytes()]),
            scope: ScopeValue::nothing(actor.id, times.recording),
        };
        let mut facts = core_facts(&read);
        facts.signer = gate.signing_key.and_then(|k| gate.keystore.public(&k));
        if who == self.vault.owner {
            let owner = read
                .folded
                .grant
                .standing_of(&actor)
                .into_iter()
                .find(|g| core_grant::judge::is_owner_grant(g))
                .unwrap();
            facts.grant_basis = core_decls::grant::GrantBasis::Owner { grant: owner.id };
        }
        let body = crate::core_body::all()
            .into_iter()
            .find(|v| v.decl.name == verb)
            .unwrap();
        let result = (body.run)(&cx, &view, &input.encode(), &facts);
        assert_no_max_hops_served(&view.served(), verb.as_str());
        result.map(|answer| answer.output)
    }
}

#[derive(Clone, Copy, Debug)]
enum Limit {
    Set(i64),
    Pin(i64),
    Clear,
}
use Limit::{Clear, Pin, Set};

fn decode<T: DeserializeOwned>(answer: CallAnswer) -> T {
    postcard::from_bytes(&done(answer).0).unwrap()
}

fn assert_no_max_hops_served(served: &[crate::types::ServedRow], label: &str) {
    let limit = MAX_HOPS;
    let key = limit.as_str().as_bytes();
    for row in served {
        assert!(
            !row.key.key.windows(key.len()).any(|w| w == key),
            "{label} served max_hops: {:?}",
            row.key
        );
    }
}

fn exercise_one_hop(
    powers: &[Name],
    mut check: impl FnMut(&mut Sweep, &Device, GrantId, ProjectId, Place, bool),
) {
    let mut h = Sweep::open();
    let sponsor = h.vault.admit(PersonKind::Human, "sponsor");
    let d = h.vault.device(PersonKind::Human, "d1");
    let (inside, place) = h.project("proj-a", None, true);
    let outside = h.project("proj-out", None, true);
    let mut sponsor_powers = vec![powers::GIVE];
    sponsor_powers.extend_from_slice(powers);
    let parent = h.give(sponsor, None, &sponsor_powers);
    let grant = h.delegate(sponsor, parent, d.person, None, powers);
    for (slot, hops, allowed) in [
        (SettingPlace::Vault, 0, [false, false]),
        (SettingPlace::Vault, 1, [true, true]),
        (SettingPlace::Project(inside.0), 0, [false, true]),
    ] {
        h.limit(slot, Set(hops));
        for ((project, place), expected) in [(inside, place), outside].into_iter().zip(allowed) {
            check(&mut h, &d, grant, project, place, expected);
        }
    }
}

#[test]
fn max_hops_sweep_guard_required_power_and_act_power_live() {
    let branch = mh_act_branch_power();
    exercise_one_hop(
        &[branch.clone(), MH_WORK, MH_READ_FACT],
        |h, d, grant, _, place, allowed| {
            let times = h.vault.next_time();
            let gate = &h.vault.gate;
            let read = gate.read_state(times);
            let reach = Reach::At(place);
            assert_eq!(
                is_already_open(&read, d.person, false, &branch, &place, &reach),
                allowed
            );
            let chain = judge::parent_chain_of(&read, &place).unwrap();
            let desc = read
                .folded
                .act_power_descriptor(&read.tables, &MH_ACT_OP)
                .unwrap();
            for (verb, power, descriptor) in [
                (MH_ACT_OP, branch.clone(), Some(&desc)),
                (MH_WORK, MH_WORK, None),
            ] {
                let id = CallId::of(&[verb.as_str().as_bytes(), &h.vault.seq.to_le_bytes()]);
                let req = d.request(&h.vault, id, verb.clone(), plain(&()), place, times);
                let flight = admitted(gate, req.clone(), times);
                let decl = &flight.row.entry.decl;
                let input = judge::read_input(decl, &req).unwrap();
                let judged = judge_power_for_flight(gate, &read, &flight, decl, &input, None);
                assert_eq!(
                    matches!(judged, JudgePowerOutcome::Power(_)),
                    allowed,
                    "required {verb} at {place:?}"
                );
                let covered = live_grant_covers(
                    &read,
                    grant,
                    &Holder::person(d.person),
                    &power,
                    &reach,
                    &chain,
                    descriptor,
                    read.folded.role_table(),
                    &Value::Absent,
                    true,
                    false,
                );
                assert_eq!(covered, allowed, "ceiling {verb} at {place:?}");
            }
            check_resume(h, d, grant, place, allowed);
        },
    );
}

// Reserve under a closed vault, then re-evaluate the same one-hop grant at resume.
fn check_resume(h: &mut Sweep, d: &Device, grant: GrantId, place: Place, allowed: bool) {
    use crate::kinds::opening;
    let gate = &h.vault.gate;
    let previous = gate
        .folded
        .max_hops_in_force(&gate.tables.keys, &core_scope::ParentChain::default());
    h.limit(SettingPlace::Vault, Set(0));
    let request = OpeningRequest {
        key: mh_act_branch_power(),
        requester_reason: format!("resume-{}", h.vault.seq),
        target: None,
    };
    let (held, _) = held_of(
        h.vault
            .call_as(d, REQUEST_OPENING, plain(&request), place, None),
    );
    let snapshot = h.vault.gate.store.snapshot();
    let (row, _) = read_held(&snapshot, &held).unwrap();
    let binding = opening::Binding {
        requester: d.person,
        key: request.key,
        reach: Reach::At(place),
        ask: row.ask,
        held,
        request: row.request,
        attached: false,
    };
    let receipt = ReceiptId::of(&[b"rcpt", &held.0.to_stored()]);
    let approval = opening::approve(&snapshot, &binding, receipt, Some(grant)).unwrap();
    // Settle the real ask against the existing delegation. A fresh Give here
    // would bypass the hop limit with an independent direct grant.
    let owner = h.vault.owner;
    let answer = core_checkin::AnswerGiven {
        ask: row.ask,
        by: owner,
        reply: Reply::ApproveAlways,
        proof: CheckinProofKind::HolderKey,
        strength: core_people::Strength::Key,
        effect: row.effect,
    };
    let evidence = core_checkin::ask::opening::Evidence {
        verified: Some(owner),
        live_owners: BTreeMap::from([(owner, PersonKind::Human)]),
        frozen_write: false,
        grant_decision: true,
    };
    let here = core_checkin::Here {
        machine: h.vault.gate.machine,
        copy: h.vault.gate.copy.storage,
        now: Moment(h.vault.seq),
    };
    let (settlement, fresh) =
        core_checkin::ask::opening::settle(&snapshot, &answer, &evidence, &here).unwrap();
    assert!(fresh);
    h.apply_batch(approval.and(settlement), "approve-slot");
    h.limit(SettingPlace::Vault, Set(previous as i64));
    let times = h.vault.next_time();
    let answer = resume_held(&mut h.vault.gate, held, times);
    if allowed {
        assert_eq!(
            decode::<OpeningOutcome>(answer),
            OpeningOutcome::KeyOpened {
                key: binding.key.clone(),
                reach: binding.reach,
                grant,
            }
        );
    } else {
        assert_eq!(
            refused(answer).0.word,
            crate::call::words::OWNER_ACCESS_CHANGED
        );
    }
    match opening::release(&h.vault.gate.store.snapshot(), &binding) {
        Ok(batch) => h.apply_batch(batch, "release-slot"),
        Err(opening::Error::Mismatch) => {}
        Err(error) => panic!("release reservation: {error:?}"),
    }
}

#[test]
fn max_hops_sweep_guard_due_and_gate_facts_and_seat_live() {
    exercise_one_hop(
        &[MH_WORK, MH_JOB, setting_verbs::SET],
        |h, d, grant, project, place, allowed| {
            let times = h.vault.next_time();
            let now = times.authority;
            let due = DueItem {
                key: DueKey::new(MH_JOB, None),
                location: Location::At(place),
                place,
                power: None,
                paid: false,
                occurrence: now,
                due_at: now,
                trigger: Trigger::At(now),
                armed_by: Some(ArmedBy {
                    who: d.person.0,
                    grant: Some(grant.0),
                    by_arming_power: true,
                }),
                cursor: None,
                requested: false,
                retry: None,
                failures: 0,
                verdict: DueVerdict::Start,
                about: None,
                program: None,
            };
            let gate = &h.vault.gate;
            let job = gate.tables.jobs.get(&MH_JOB).unwrap();
            assert_eq!(
                armer_holds_for_test(gate, &due, job, times),
                allowed,
                "due at {place:?}"
            );
            let query = HoldsPowerRequest {
                holder: Holder::person(d.person),
                power: MH_WORK,
            };
            let output = done(h.vault.call_at(MH_CHECK_HOLDS, plain(&query), place)).0;
            assert_eq!(
                HoldsPowerAnswer::read(&output).unwrap().holds,
                allowed,
                "gate.facts at {place:?}"
            );

            let slot = core_setting::SlotId {
                key: KEY_MODEL_ROLES,
                place: SettingPlace::Project(project.0),
            };
            let seat = SeatSlotWrite {
                place: slot.place,
                role: "worker".into(),
                seen: h.vault.gate.folded.setting.heads(&slot),
                change: SeatSlotChange::Replace(vec![format!("offer-{}", h.vault.seq)]),
            };
            let answer = h
                .vault
                .call_as(d, setting_verbs::SEAT_SLOT, plain(&seat), place, None);
            assert_eq!(
                matches!(answer, CallAnswer::Done { .. }),
                allowed,
                "seat at {place:?}: {answer:?}"
            );
        },
    );
}

fn approval(gate: &crate::Gate, held: crate::types::HeldId) -> AnswerArgs {
    let (row, _) = read_held(&gate.store.snapshot(), &held).unwrap();
    AnswerArgs {
        ask: row.ask,
        effect: row.effect,
        reply: Reply::ApproveOnce,
        proof: CheckinProofKind::HolderKey,
    }
}

fn preview<'a>(asks: &'a [OpenAskSeen], answer: &AnswerArgs) -> &'a OpeningPreview {
    asks.iter()
        .find(|a| a.ask == answer.ask)
        .expect("holder sees ask")
        .opening
        .as_ref()
        .expect("opening preview")
}

#[test]
fn max_hops_sweep_guard_held_power_and_opening_live() {
    let mut h = Sweep::open();
    let sponsor = h.vault.device(PersonKind::Human, "sponsor");
    let d = h.vault.device(PersonKind::Human, "d1");
    let giver = h.vault.device(PersonKind::Human, "d1-give");
    let asker = h.vault.device(PersonKind::Human, "asker");
    let v0 = h.vault.device(PersonKind::Human, "asker-v0");
    let p0 = h.vault.device(PersonKind::Human, "asker-p0");
    let (project, inside) = h.project("proj-a", None, false);
    let (_, outside) = h.project("proj-out", None, false);
    let slot = SettingPlace::Project(project.0);
    let parent = h.give(
        sponsor.person,
        Some(roles::MEMBER),
        &[powers::READ, ANSWER, powers::GIVE, MH_WORK, MH_GUARDED],
    );
    h.give(d.person, Some(roles::MEMBER), &[powers::READ, ANSWER]);
    h.delegate(
        sponsor.person,
        parent,
        d.person,
        None,
        &[powers::GIVE, MH_WORK, MH_GUARDED],
    );
    h.give(giver.person, None, &[powers::READ, ANSWER, MH_WORK]);
    h.delegate(sponsor.person, parent, giver.person, None, &[powers::GIVE]);
    h.give(asker.person, None, &[MH_GUARDED]);

    let hold = |h: &mut Sweep, who: &Device, place: Place, delegate: bool| {
        let times = h.vault.next_time();
        let id = CallId::of(&[b"hold", &h.vault.seq.to_le_bytes()]);
        let req = who.request(&h.vault, id, MH_WORK, plain(&()), place, times);
        let gate = &mut h.vault.gate;
        let (held, _) = held_of(crate::call::hold_direct_for_power(gate, req, times, None));
        let answer = approval(gate, held);
        let (ask, _) = core_checkin::read_ask(&gate.store.snapshot(), answer.ask).unwrap();
        let rung = ask
            .rungs
            .iter()
            .find(|r| r.kind == RungKind::Holders)
            .expect("holder rung");
        assert!(rung.people.contains(&sponsor.person));
        assert_eq!(rung.people.contains(&d.person), delegate);
        answer
    };
    let open = |h: &mut Sweep, who: &Device| {
        decode::<Vec<OpenAskSeen>>(
            h.vault
                .call_as(who, OPEN_ASKS, plain(&()), vault_place(), None),
        )
    };
    let may_give = |asks: &[OpenAskSeen], answer: &AnswerArgs| {
        preview(asks, answer)
            .choices
            .iter()
            .any(|c| c.choice == Reply::ApproveAlways)
    };

    h.limit(SettingPlace::Vault, Set(0));
    hold(&mut h, &v0, inside, false);
    h.limit(SettingPlace::Vault, Set(1));
    let a = hold(&mut h, &asker, inside, true);
    let b = hold(&mut h, &asker, outside, true);
    let seen = open(&mut h, &d);
    let id = |answer: &AnswerArgs| {
        preview(&seen, answer)
            .choices
            .iter()
            .find(|c| c.choice == answer.reply && c.proof == answer.proof)
            .expect("ApproveOnce by holder")
            .call_id
    };
    let id_a = id(&a);
    let id_b = id(&b);
    assert!(may_give(&open(&mut h, &giver), &a));

    h.limit(slot, Set(0));
    hold(&mut h, &p0, inside, false);
    let seen = open(&mut h, &d);
    assert!(!seen.iter().any(|ask| ask.ask == a.ask));
    assert!(seen.iter().any(|ask| ask.ask == b.ask));
    assert!(!may_give(&open(&mut h, &giver), &a));
    assert!(open(&mut h, &sponsor).iter().any(|ask| ask.ask == a.ask));

    // The old preview must be checked again at answer, then again before the held work commits.
    let deny = h.vault.call_as(&d, ANSWER, plain(&a), inside, Some(id_a));
    assert_eq!(refused(deny).0.word, core_grant::words::MISSING_POWER);
    h.limit(slot, Clear);
    done(h.vault.call_as(&d, ANSWER, plain(&a), inside, Some(id_a)));
    done(h.vault.call_as(&d, ANSWER, plain(&b), outside, Some(id_b)));
    let runs = h.work_runs.load(Ordering::SeqCst);
    h.limit(slot, Set(0));
    let times = h.vault.next_time();
    let report = h.vault.gate.tick(times, TickBudget::default());
    assert_eq!(report.refused.len(), 1, "{:?}", report.refused);
    assert_eq!(
        report.refused[0].word,
        crate::call::words::OWNER_ACCESS_CHANGED
    );
    assert_eq!(h.work_runs.load(Ordering::SeqCst), runs + 1);

    h.limit(slot, Clear);
    let guarded = |h: &mut Sweep, place| {
        let (held, _) = held_of(h.vault.call_as(&asker, MH_GUARDED, plain(&()), place, None));
        approval(&h.vault.gate, held)
    };
    let a = guarded(&mut h, inside);
    let b = guarded(&mut h, outside);
    h.limit(slot, Set(0));
    let deny = h.vault.call_as(&d, ANSWER, plain(&a), vault_place(), None);
    assert_eq!(
        refused(deny).0.word,
        core_checkin::words::ANSWERER_WOULD_ASK
    );
    done(
        h.vault
            .call_as(&sponsor, ANSWER, plain(&a), vault_place(), None),
    );
    done(h.vault.call_as(&d, ANSWER, plain(&b), vault_place(), None));
}

#[test]
fn max_hops_sweep_guard_core_bodies_and_setting_authority_live() {
    let mut h = Sweep::open();
    let sponsor = h.vault.admit(PersonKind::Human, "sponsor");
    let d1 = h.vault.admit(PersonKind::Human, "d1");
    let d2 = h.vault.admit(PersonKind::Human, "d2");
    let bystander = h.vault.admit(PersonKind::Human, "bystander");
    let agent = h.vault.admit(PersonKind::Agent, "companion-agent");
    let (parent_id, parent) = h.project("parent-proj", None, true);
    let (child_id, child) = h.project("child-proj", Some(parent_id), true);
    let (_, outside) = h.project("out-proj", None, true);
    let powers = [
        powers::GIVE,
        mh_act_branch_power(),
        MH_ACT_OP,
        MH_WORK,
        MH_JOB,
        setting_verbs::SET,
        secret_verbs::LIST,
        people_verbs::BIND_COMPANION,
    ];
    let grant = h.give(sponsor, Some(roles::ADMIN), &powers);
    let first = h.delegate(sponsor, grant, d1, Some(roles::ADMIN), &powers[1..]);
    h.delegate(d1, first, d2, Some(roles::ADMIN), &powers[1..]);

    for (place, tag) in [(parent, "parent"), (child, "child"), (outside, "out")] {
        let secret = SecretPutArgs {
            bindings: vec![SecretBinding {
                account: Id::of(SWEEP_PURPOSE, &[b"acct", tag.as_bytes()]),
                destination: Destination {
                    host: format!("{tag}.example.com"),
                    subdomains: false,
                },
                purpose: Name::new("mh_probe.secret"),
            }],
            placement: Placement::BearerHeader,
            paid: false,
            value: format!("secret-{tag}").into_bytes(),
        };
        done(h.vault.call_at(secret_verbs::PUT, plain(&secret), place));
    }
    let facet = |tag: &[u8]| Place {
        facet: Axis::One(Id::of(SWEEP_PURPOSE, &[tag])),
        ..vault_place()
    };
    let room = facet(b"room-facet");
    let thread = facet(b"thread-facet");
    let room_id: Id = decode(
        h.vault
            .call_at(scope_verbs::MAKE_ROOM, frame_at(room, &()), room),
    );
    let thread_id: Id = decode(h.vault.call_at(
        scope_verbs::START_THREAD,
        frame_at(thread, &room_id),
        thread,
    ));

    h.limit(SettingPlace::Vault, Set(1));
    h.limit(SettingPlace::Project(parent_id.0), Set(0));
    h.limit(SettingPlace::Project(child_id.0), Pin(2));
    let times = h.vault.next_time();
    let read = h.vault.gate.read_state(times);
    let view = NarrowedView::new(
        &read,
        BodyOf::Core,
        Reader::Everything {
            reader: h.vault.owner.0,
            at: times.recording,
        },
        Vec::new(),
    );
    let auth = SettingAuthority::live(&read.folded, &read.tables.keys, &view, times.authority);
    let facts = core_facts(&read);
    let desc = facts.act_power_descriptor(&MH_ACT_OP).unwrap();
    // The outside project inherits the vault limit. The child pin overrides its parent.
    for (place, reach, job_place, allowed) in [
        (vault_place(), Reach::Vault, outside, [true, false]),
        (parent, Reach::At(parent), parent, [false, false]),
        (child, Reach::At(child), child, [true, true]),
    ] {
        let chain = judge::parent_chain_of(&read, &place).unwrap();
        let query = WhoMayArgs {
            verb: Some(MH_ACT_OP),
        };
        let output = h
            .core(act_switch::WHO_MAY, h.vault.owner, place, plain(&query))
            .unwrap();
        let who: WhoMayAnswer = postcard::from_bytes(&output).unwrap();
        for (person, expected) in [d1, d2].into_iter().zip(allowed) {
            let holder = Holder::person(person);
            let permitted = match auth.set_grant_at(holder, &reach) {
                SetGrantVerdict::Allowed(_) => true,
                SetGrantVerdict::Refused(_) => false,
                SetGrantVerdict::ProposalOnly => panic!("unexpected proposal-only grant"),
            };
            assert_eq!(permitted, expected, "settings for {holder:?} at {place:?}");
            if reach == Reach::Vault {
                assert!(
                    view.served().is_empty(),
                    "vault check read rows: {:?}",
                    view.served()
                );
            }
            let query = ActPowerQuery {
                descriptor: &desc,
                holder,
                reach: &Reach::At(place),
                chain: &chain,
                route: ActPowerRoute::Direct {
                    direct_owner_eligible: false,
                    machine_reach: AgentReach::Acts,
                    run_grants: None,
                },
                context: ActPowerContext::Live {
                    authority_now: times.authority,
                    recording_now: times.recording,
                    pause_after: &Value::Absent,
                    last_use_of: &|_| None,
                },
                role_presets: None,
            };
            assert_eq!(
                facts.act_power_at(&query).allowed().is_some(),
                expected,
                "act power at {place:?}"
            );
            assert_eq!(
                who.acts[0].holders.iter().any(|h| h.holder == holder),
                expected,
                "who may at {place:?}"
            );
            let arm = ArmJob {
                job: MH_JOB,
                subject: None,
                trigger: Some(Trigger::At(Moment(h.vault.seq + 60_000))),
            };
            let result = h.core(
                schedule_verbs::ARM,
                person,
                job_place,
                frame_at(job_place, &arm),
            );
            assert_eq!(
                result.is_ok(),
                expected,
                "arming at {job_place:?}: {result:?}"
            );
        }
    }
    assert_no_max_hops_served(&view.served(), "SettingAuthority::live");
    for (person, visible) in [
        (d1, BTreeSet::from([outside, child])),
        (d2, BTreeSet::from([child])),
    ] {
        let out = h
            .core(secret_verbs::LIST, person, vault_place(), plain(&()))
            .unwrap();
        let list: SecretList = postcard::from_bytes(&out).unwrap();
        let places: BTreeSet<_> = list.secrets.iter().map(|s| s.place).collect();
        assert_eq!(places, visible);
    }

    let check = |h: &mut Sweep, who: PersonId, expected| {
        let pin = SlotValue {
            key: MH_NORMAL_KEY,
            place: SettingPlace::Vault,
            value: Value::Text("probe".into()),
        }
        .with_mode(WriteMode::Pin);
        let add = ThreadAdd {
            thread: thread_id,
            who: bystander.0,
            history: History::FromNow,
        };
        let bind = BindCompanionArgs {
            agent,
            behind: sponsor,
        };
        for (verb, place, frame) in [
            (setting_verbs::SET, vault_place(), plain(&pin)),
            (scope_verbs::ADD_TO_THREAD, thread, frame_at(thread, &add)),
            (people_verbs::BIND_COMPANION, vault_place(), plain(&bind)),
        ] {
            let result = h.core(verb.clone(), who, place, frame);
            assert_eq!(result.is_ok(), expected, "{verb} by {who:?}: {result:?}");
        }
    };
    check(&mut h, d1, true);
    check(&mut h, d2, false);
    h.limit(SettingPlace::Vault, Set(0));
    check(&mut h, d1, false);
}
