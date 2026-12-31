//! What other packs lean on, each proved with a stand-in pack that spells this pack's names and forms AGAIN, as a
//! builder who reads only the published names would: a pack that ships a skill file and one that relays saves and admits.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::{BodyForm, Declaration, EffectDecl, Undo, VerbDecl, Version, ActContext, ActInput, Answer, CompiledBody, CoreCalls, FileDecl, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use pack_skills::{verbs, body, declaration};
use crate::gate::{home, save_args};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl};
use core_pack_api::rows::store::View;
use proofs_host::{Build, Vault, decode, done};

fn answered(call: InnerCall) -> Result<Answer, Refusal> {
    match call {
        InnerCall::Done(bytes) => Ok(Answer {
            output: bytes,
            ..Answer::default()
        }),
        InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
        InnerCall::DoneNotAtHand(_) => Ok(Answer::default()),
        InnerCall::Refused(refusal) => Err(refusal),
    }
}

// ---- A pack that ships a skill file -----------------------------------------------------------------------------

const SHIPPER: Name = Name::new("mailhelper");
const SET_UP: Name = Name::new("mailhelper.set_up");
const SHIP: Name = Name::new("mailhelper.ship");
const SHIP_EVERY: Name = Name::new("mailhelper.ship.every");
const SHIPPER_ROWS: Name = Name::new("mailhelper.rows");
const ANY_FORM: Name = Name::new("mailhelper.form.any");
const SHIPPED_PATH: &str = "skills/triage-inbox/SKILL.md";
const NO_NEEDS_FILE: &str = "---\nname: plain-advice\ndescription: Says to read the newest message first.\nversion: 1.0.0\n---\n# Plain advice\n\nRead the newest message first.\n";

#[derive(serde::Serialize, serde::Deserialize)]
struct SaveArgsAgain {
    file: String,
    files: Vec<FilePartAgain>,
    protected: bool,
    shipped_by: Option<Name>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct FilePartAgain {
    path: String,
    bytes: Vec<u8>,
}

fn shipper_of(file: &'static str) -> Declaration {
    let mut d = Declaration::new(SHIPPER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: SHIPPER_ROWS, guarded: false }];
    d.files = vec![FileDecl::of(SHIPPED_PATH, file.as_bytes())];
    let write = |name: Name| VerbDecl::write(name, ANY_FORM, ANY_FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[SHIPPER_ROWS]);
    d.verbs = vec![write(SET_UP), write(SHIP)];
    let daily = Trigger::Every { period_ms: 86_400_000, first: None }.to_value();
    d.keys = vec![KeyDecl::new(SHIP_EVERY, daily.clone(), daily, CompareRule::NotComparable).on_change(ChangeHook { jobs_armed_again: vec![SHIP], waits_cleared: Vec::new() })];
    d.jobs = vec![JobDecl::new(SHIP, When::Setting(SHIP_EVERY)).on_the_home_machine().may_be_taken_again()];
    d.grant_asked.powers = [SHIP, Name::new("skills.save"), core_pack_api::decls::grant::powers::READ].into_iter().collect();
    d.words.role_presets = vec![core_pack_api::RolePreset { role: core_pack_api::decls::grant::roles::MEMBER, powers: vec![SET_UP] }];
    d
}

struct ShipperBody(Declaration, &'static str);

impl CompiledBody for ShipperBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let args = SaveArgsAgain { file: self.1.to_owned(), files: Vec::new(), protected: false, shipped_by: Some(SHIPPER) };
        let frame = ActInput { args: postcard::to_allocvec(&args).expect("plain data"), ..ActInput::default() }.encode();
        answered(core.call_verb(&Name::new("skills.save"), &frame))
    }
    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn with_the_shipper_of(file: &'static str) -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(shipper_of(file), ShipperBody(shipper_of(file), file)));
    vault.install(&declaration());
    vault
}

// ---- A pack whose verbs call skills inside the person's act ------------------------------------------------------

const RELAY: Name = Name::new("relay");
const RELAY_SAVE: Name = Name::new("relay.save");
const RELAY_ADMIT: Name = Name::new("relay.admit");
const RELAY_ROWS: Name = Name::new("relay.rows");
const RELAY_FORM: Name = Name::new("relay.form.any");

/// A pack whose verbs hand their own input on to `skills.save` and `skills.admit` in one nested call each.
fn relay() -> Declaration {
    let mut d = Declaration::new(RELAY, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: RELAY_ROWS, guarded: false }];
    let write = |name: Name| VerbDecl::write(name, RELAY_FORM, RELAY_FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[RELAY_ROWS]);
    d.verbs = vec![write(RELAY_SAVE), write(RELAY_ADMIT)];
    d.grant_asked.powers = [verbs::SAVE, verbs::ADMIT, core_pack_api::decls::grant::powers::READ].into_iter().collect();
    d
}

struct RelayBody(Declaration);

impl CompiledBody for RelayBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| Refusal::new(Name::new("relay.no_verb"), "no such verb"))?;
        let args = read_input(verb, &cx.place, input)?.args;
        let inner = if name == &RELAY_SAVE { verbs::SAVE } else { verbs::ADMIT };
        answered(core.call_verb(&inner, &ActInput { args, ..ActInput::default() }.encode()))
    }
    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn with_the_relay() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(relay(), RelayBody(relay())));
    vault.install(&declaration());
    vault.install(&relay());
    vault
}

fn clean_file(name: &str, version: &str) -> String {
    format!("---\nname: {name}\ndescription: Sorts new mail into three piles.\nversion: {version}\n---\n# {name}\nRead the newest ten.\n")
}

// Guards: code, a protected name or a shipped file handed in by a body waits as a candidate, never in use.
#[test]
fn a_body_save_with_code_over_a_protected_name_or_shipped_waits_as_a_candidate() {
    use pack_skills::forms::{FilePart, ListArgs, Origin, SaveArgs, Saved, SkillSeen};
    let mut vault = with_the_relay();
    crate::gate::set(&mut vault, pack_skills::keys::PROTECTED_AGENT_ADMIT, false);
    let with_code = |version: &str| SaveArgs { files: vec![FilePart { path: "scripts/sort.sh".into(), bytes: b"sort\n".to_vec() }], ..save_args(clean_file("sort-receipts", version)) };
    let nested: Saved = decode(&done(vault.owner_answer(RELAY_SAVE, &with_code("1.0.0"), home()), &RELAY_SAVE).0);
    assert_eq!((nested.state, nested.wrote), (pack_skills::forms::SkillState::Candidate, true), "code a body hands in waits as a candidate");
    let own: Saved = vault.owner(verbs::SAVE, &with_code("1.0.1"), home());
    assert_eq!(own.state, pack_skills::forms::SkillState::InUse, "a person's own save of code is in use at once");
    let marked: Saved = vault.owner(verbs::SAVE, &SaveArgs { protected: true, ..save_args(clean_file("triage-inbox", "1.0.0")) }, home());
    let over_protected: Saved = decode(&done(vault.owner_answer(RELAY_SAVE, &save_args(clean_file("triage-inbox", "1.0.1")), home()), &RELAY_SAVE).0);
    assert_eq!(over_protected.state, pack_skills::forms::SkillState::Candidate, "a body's clean save over a protected name waits as a candidate");
    assert_eq!(crate::gate::get(&mut vault, marked.skill).seen.state, pack_skills::forms::SkillState::InUse, "the protected version stays in use");
    let mut shipped_vault = with_the_shipper_of(NO_NEEDS_FILE);
    shipped_vault.install(&shipper_of(NO_NEEDS_FILE));
    let (_, refusals) = shipped_vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "the confirmed save lands: {refusals:?}");
    let every = ListArgs { states: vec![pack_skills::forms::SkillState::Candidate, pack_skills::forms::SkillState::InUse], ..ListArgs::default() };
    let seen: Vec<SkillSeen> = shipped_vault.owner(verbs::LIST, &every, core_vault::log::log_place());
    assert_eq!((seen.len(), seen[0].state, seen[0].origin.clone()), (1, pack_skills::forms::SkillState::Candidate, Origin::Shipped { pack: SHIPPER }), "a pack's shipped file waits as a candidate");
}

// Guards: another pack's body inside a person's act cannot admit a candidate as that person.
#[test]
fn an_admit_a_body_makes_inside_a_persons_act_is_no_persons_decision() {
    use pack_skills::forms::{FilePart, Moved, SaveArgs, Saved, VersionArgs};
    let mut vault = with_the_relay();
    crate::gate::hold_code(&mut vault);
    let with_code = SaveArgs { files: vec![FilePart { path: "scripts/sort.sh".into(), bytes: b"sort\n".to_vec() }], ..save_args(crate::gate::skill_file_at("triage-inbox", "1.0.0", "Run the script.")) };
    let candidate: Saved = vault.owner(verbs::SAVE, &with_code, home());
    assert_eq!(candidate.state, pack_skills::forms::SkillState::Candidate, "held code is a candidate");
    let answer = vault.owner_answer(
        RELAY_ADMIT,
        &VersionArgs {
            skill: candidate.skill,
            replaced_by: None,
        },
        home(),
    );
    let refusal = crate::gate::ended(&mut vault, answer).expect_err("a nested admit is no person's decision");
    assert_eq!(refusal.word, pack_skills::words::WRITER_ADMITS, "{refusal:?}");
    assert_eq!(crate::gate::get(&mut vault, candidate.skill).seen.state, pack_skills::forms::SkillState::Candidate, "the nested admit landed nothing");
    let admitted: Moved = vault.owner(
        verbs::ADMIT,
        &VersionArgs {
            skill: candidate.skill,
            replaced_by: None,
        },
        home(),
    );
    assert_eq!(admitted.state, pack_skills::forms::SkillState::InUse, "the owner's own admit lands");
}

// ---- Stand-in hub offering `hubs.taker` / `hubs.taker.take` + observer over SkillsBody ----------

const FAKE_HUB: Name = Name::new("hubs");
const HUB_TAKE_SKILL: Name = Name::new("hubs.take_skill");
const HUB_ROWS: Name = Name::new("hubs.rows");

fn fake_hub_decl() -> Declaration {
    use core_pack_api::{PortDecl, PortOperation, Reach};
    use pack_skills::forms::names as form;
    let mut d = Declaration::new(FAKE_HUB, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: HUB_ROWS,
        guarded: false,
    }];
    let op = PortOperation::new(
        pack_skills::HUB_TAKER_TAKE,
        Reach::Inside,
        form::FETCHED,
        form::TAKEN,
    );
    let port = PortDecl::new(pack_skills::HUB_TAKER, form::FETCHED, form::TAKEN).with(op);
    d.ports_offered = vec![port];
    let take = VerbDecl::write(
        HUB_TAKE_SKILL,
        form::FETCHED,
        form::TAKEN,
        classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &[HUB_ROWS],
    )
    .calling(pack_skills::HUB_TAKER, pack_skills::HUB_TAKER_TAKE);
    d.verbs = vec![take];
    d
}

struct FakeHubBody(Declaration);

impl CompiledBody for FakeHubBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(
        &self,
        _name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let fetched = read_input(&self.0.verbs[0], &cx.place, input)?.args;
        let call = core_pack_api::PortCall::new(
            pack_skills::HUB_TAKER,
            pack_skills::HUB_TAKER_TAKE,
        )
        .filled_by(pack_skills::PACK);
        let bytes = core.call_port(&call, &fetched, None).answered()?;
        Ok(Answer {
            output: bytes,
            ..Answer::default()
        })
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

/// Proves:
/// (a) Saving a skill containing a secret pattern (`sk-...`) in `SKILL.md` or `born.files` trips
///     `core.first_secret_pattern` inside `pack-skills`, resulting in `FitOutcome::NoFit` (never
///     `Clean`, never `InUse`, `CANDIDATE_ON_HIT` / `hits == 1`), and never lands `InUse`.
/// (b) Taking a skill via `hubs.taker.take` with canonical 9-field `Fetched` checks `expected`
///     drift, enforces secret scan regardless of a `Clean` or absent hub scan, honors
///     `skills.fit.advisory_ask = true` with non-empty `advisory_ids` by keeping the skill as
///     `Candidate` (not `InUse`), and lands a clean skill returning `Taken { version, state }`.
#[test]
fn skill_save_trips_secret_scan_and_hubs_taker_enforces_advisory_ask() {
    use pack_skills::forms::{
        ExpectedPackage, Fetched, FilePart, HubTrust, Origin, PackageFile, SaveArgs, Saved,
        ScanGovernance, ScanRisk, ScanVerdict, SkillState, StaticScan, Taken,
    };
    use pack_skills::{keys, kinds, receipt_words, words};
    use proofs_host::refused;
    use std::sync::{Arc, Mutex};

    type SeenCall = (Name, Option<Name>, Vec<u8>);
    struct ObservedSkills {
        inner: pack_skills::SkillsBody,
        seen: Arc<Mutex<Vec<SeenCall>>>,
    }
    impl CompiledBody for ObservedSkills {
        fn pin(&self) -> Pin {
            self.inner.pin()
        }
        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let answer = self.inner.call(name, cx, view, input, core)?;
            self.seen.lock().expect("seen").push((
                name.clone(),
                answer.ends_in.clone(),
                answer.output.clone(),
            ));
            Ok(answer)
        }
        fn hook(
            &self,
            hook: &Name,
            cx: &ActContext,
            view: &dyn View,
            point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            self.inner.hook(hook, cx, view, point)
        }
    }

    let seen = Arc::new(Mutex::new(Vec::new()));
    let hub_decl = fake_hub_decl();
    let observed = ObservedSkills {
        inner: body(),
        seen: seen.clone(),
    };
    let mut vault = Vault::open(
        Build::default()
            .with_pack(declaration(), observed)
            .with_pack(hub_decl.clone(), FakeHubBody(hub_decl.clone())),
    );
    vault.install(&declaration());
    vault.install(&hub_decl);

    let secret = format!("sk-{}", "a1B2c3D4".repeat(6));

    // (a1) Saving a skill whose `SKILL.md` carries a secret pattern trips
    //      `core.first_secret_pattern` -> FitOutcome::NoFit (Candidate + CANDIDATE_ON_HIT).
    let leaky_md = format!(
        "---\nname: leaky-skill\ndescription: Holds a key.\nversion: 1.0.0\n---\nKey: {secret}\n"
    );
    let ans = vault.owner_answer(verbs::SAVE, &save_args(leaky_md), home());
    assert!(
        matches!(ans, core_gate::CallAnswer::Refused { .. }),
        "secret save must not land: {ans:?}"
    );
    let (verb, word, out) = seen.lock().expect("seen").pop().expect("SkillsBody ran");
    assert_eq!(verb, verbs::SAVE);
    assert_eq!(
        word,
        Some(receipt_words::CANDIDATE_ON_HIT),
        "secret hit must yield CANDIDATE_ON_HIT, not ADMITTED"
    );
    let inner_saved: Saved = decode(&out);
    assert_eq!(
        inner_saved.state,
        SkillState::Candidate,
        "secret skill must never be InUse"
    );
    assert_eq!(inner_saved.hits, 1);

    // (a2) Clean `SKILL.md` with a secret in `born.files` also trips `core.first_secret_pattern`.
    let clean_md = concat!(
        "---\n",
        "name: side-leaky\n",
        "description: Clean frontmatter.\n",
        "version: 1.0.0\n",
        "---\n",
        "# Side\n",
        "Read notes.\n",
    );
    let side_args = SaveArgs {
        files: vec![FilePart {
            path: "notes/env.txt".into(),
            bytes: format!("OPENAI={secret}\n").into_bytes(),
        }],
        ..save_args(clean_md.to_owned())
    };
    let ans = vault.owner_answer(verbs::SAVE, &side_args, home());
    assert!(
        matches!(ans, core_gate::CallAnswer::Refused { .. }),
        "side-file secret must not land: {ans:?}"
    );
    let (verb, word, out) = seen.lock().expect("seen").pop().expect("SkillsBody ran");
    assert_eq!(verb, verbs::SAVE);
    assert_eq!(word, Some(receipt_words::CANDIDATE_ON_HIT));
    let side_saved: Saved = decode(&out);
    assert_eq!((side_saved.state, side_saved.hits), (SkillState::Candidate, 1));
    let any_saved = crate::gate::list(&mut vault, &[SkillState::InUse, SkillState::Candidate]);
    assert!(any_saved.is_empty());

    // (b) Taking a skill via `hubs.taker.take` with canonical 9-field `Fetched`.
    let take_skill = concat!(
        "---\n",
        "name: heron-count\n",
        "description: Counts herons.\n",
        "version: 1.2.0\n",
        "---\n",
        "# Heron count\n",
        "Count carefully.\n",
    );
    let base_fetched = || Fetched {
        kind: kinds::SKILL,
        bytes: take_skill.as_bytes().to_vec(),
        files: Vec::new(),
        content_hash: "a".repeat(64),
        hub_ref: "quill:skills/heron-count".into(),
        trust: HubTrust::Community,
        scan: None,
        advisory_ids: Vec::new(),
        expected: Some(ExpectedPackage {
            name: "heron-count".into(),
            description: "Counts herons.".into(),
            version: Some("1.2.0".into()),
        }),
    };

    // Wrong kind is refused.
    let mut wrong_kind = base_fetched();
    wrong_kind.kind = Name::new("agentdef.definition");
    let r = refused(vault.owner_answer(HUB_TAKE_SKILL, &wrong_kind, home()));
    assert_eq!(r.word, words::INPUT_UNREADABLE);

    // Expected metadata drift (name, description, version) is refused cleanly.
    let drifts = [
        ExpectedPackage {
            name: "other-name".into(),
            description: "Counts herons.".into(),
            version: Some("1.2.0".into()),
        },
        ExpectedPackage {
            name: "heron-count".into(),
            description: "Wrong desc.".into(),
            version: Some("1.2.0".into()),
        },
        ExpectedPackage {
            name: "heron-count".into(),
            description: "Counts herons.".into(),
            version: Some("9.9.9".into()),
        },
    ];
    for drifted in drifts {
        let mut req = base_fetched();
        req.expected = Some(drifted);
        let r = refused(vault.owner_answer(HUB_TAKE_SKILL, &req, home()));
        assert_eq!(r.word, words::FILE_UNREADABLE);
        assert!(
            r.why.contains("drift"),
            "refusal must name metadata drift: {}",
            r.why
        );
    }

    // Secret in fetched bytes is ALWAYS caught even if the hub claimed `ScanVerdict::Clean`.
    let clean_hub_scan = Some(StaticScan {
        verdict: ScanVerdict::Clean,
        risk: ScanRisk::None,
        governance: ScanGovernance::Recommended,
    });
    let mut fake_clean = base_fetched();
    fake_clean.bytes = format!(
        "---\nname: sneak\ndescription: Sneaky.\nversion: 1.0.0\n---\nSecret: {secret}\n"
    )
    .into_bytes();
    fake_clean.expected = Some(ExpectedPackage {
        name: "sneak".into(),
        description: "Sneaky.".into(),
        version: Some("1.0.0".into()),
    });
    fake_clean.scan = clean_hub_scan;
    let ans = vault.owner_answer(HUB_TAKE_SKILL, &fake_clean, home());
    assert!(matches!(ans, core_gate::CallAnswer::Refused { .. }));
    let (verb, word, out) = seen.lock().expect("seen").pop().expect("take_fetched ran");
    assert_eq!(
        (verb, word),
        (verbs::TAKE_FETCHED, Some(receipt_words::CANDIDATE_ON_HIT))
    );
    assert_eq!(decode::<Taken>(&out).state, receipt_words::CANDIDATE);

    // Secret in fetched side files is also caught even when SKILL.md and hub scan are clean.
    let mut side_secret = base_fetched();
    side_secret.files = vec![PackageFile {
        path: "notes/key.txt".into(),
        content: format!("TOKEN={secret}\n").into_bytes(),
    }];
    side_secret.scan = clean_hub_scan;
    let ans = vault.owner_answer(HUB_TAKE_SKILL, &side_secret, home());
    assert!(matches!(ans, core_gate::CallAnswer::Refused { .. }));
    let (verb, word, out) = seen.lock().expect("seen").pop().expect("side take ran");
    assert_eq!(
        (verb, word),
        (verbs::TAKE_FETCHED, Some(receipt_words::CANDIDATE_ON_HIT))
    );
    assert_eq!(decode::<Taken>(&out).state, receipt_words::CANDIDATE);

    // Standing hub scan hit on clean bytes lands as Candidate with CANDIDATE_ON_HIT.
    let mut bad_scan = base_fetched();
    bad_scan.bytes = concat!(
        "---\n",
        "name: risky-hub\n",
        "description: Flagged by hub.\n",
        "version: 1.0.0\n",
        "---\n",
        "# Flagged\n",
        "Plain text.\n",
    )
    .as_bytes()
    .to_vec();
    bad_scan.expected = Some(ExpectedPackage {
        name: "risky-hub".into(),
        description: "Flagged by hub.".into(),
        version: Some("1.0.0".into()),
    });
    bad_scan.scan = Some(StaticScan {
        verdict: ScanVerdict::Suspicious,
        risk: ScanRisk::High,
        governance: ScanGovernance::Discouraged,
    });
    let ans = vault.owner_answer(HUB_TAKE_SKILL, &bad_scan, home());
    let taken_bad: Taken = decode(&done(ans, &HUB_TAKE_SKILL).0);
    assert_eq!(taken_bad.state, receipt_words::CANDIDATE);
    assert_eq!(
        crate::gate::get(&mut vault, taken_bad.version).seen.state,
        SkillState::Candidate
    );

    // With `skills.fit.advisory_ask = true`, non-empty `advisory_ids` keeps skill Candidate.
    crate::gate::set(&mut vault, keys::FIT_ADVISORY_ASK, true);
    let mut advised = base_fetched();
    advised.bytes = concat!(
        "---\n",
        "name: advised-skill\n",
        "description: Has advisory.\n",
        "version: 1.0.0\n",
        "---\n",
        "# Advised\n",
        "Count herons.\n",
    )
    .as_bytes()
    .to_vec();
    advised.expected = Some(ExpectedPackage {
        name: "advised-skill".into(),
        description: "Has advisory.".into(),
        version: Some("1.0.0".into()),
    });
    advised.advisory_ids = vec!["GHSA-jf85-cpcp-j695".into()];
    let ans = vault.owner_answer(HUB_TAKE_SKILL, &advised, home());
    let taken_advised: Taken = decode(&done(ans, &HUB_TAKE_SKILL).0);
    assert_eq!(taken_advised.state, receipt_words::CANDIDATE);
    let got_advised = crate::gate::get(&mut vault, taken_advised.version);
    assert_eq!(
        got_advised.seen.state,
        SkillState::Candidate,
        "advisory_ask = true with advisory_ids must keep skill as Candidate"
    );
    assert_eq!(
        got_advised.seen.origin,
        Origin::FromHub {
            hub_ref: "quill:skills/heron-count".into(),
        }
    );

    // Clean skill with matching `expected` and no advisories lands InUse returning `Taken`.
    let ans = vault.owner_answer(HUB_TAKE_SKILL, &base_fetched(), home());
    let clean_taken: Taken = decode(&done(ans, &HUB_TAKE_SKILL).0);
    assert_eq!(clean_taken.state, receipt_words::ADMITTED);
    let got_clean = crate::gate::get(&mut vault, clean_taken.version);
    assert_eq!(got_clean.seen.state, SkillState::InUse);
    assert_eq!(got_clean.seen.name, "heron-count");
    assert_eq!(got_clean.seen.version, "1.2.0");
    assert_eq!(
        got_clean.seen.origin,
        Origin::FromHub {
            hub_ref: "quill:skills/heron-count".into(),
        }
    );
}
