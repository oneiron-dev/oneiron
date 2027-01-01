//! Skills called by another pack, including the hub's published take port.
use crate::gate::{get, hold_code, home, list, save_args, skill_file, version};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, Value};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, FileDecl,
    HookOutcome, HookPoint, InnerCall, Pin, PortCall, PortDecl, PortOperation, Reach, RolePreset,
    Undo, VerbDecl, Version, read_input,
};
use pack_skills::forms::{names as form, *};
use pack_skills::{
    HUB_TAKER, HUB_TAKER_TAKE, PACK, body, declaration, keys, kinds, receipt_words, verbs, words,
};
use proofs_host::{
    Build, Vault, decode, frame,
    openings::{overlaid, plain},
    refused,
};
use std::sync::mpsc;

const SHIPPER: Name = Name::new("mailhelper");
const SET_UP: Name = Name::new("mailhelper.set_up");
const SHIP: Name = Name::new("mailhelper.ship");
const SHIP_EVERY: Name = Name::new("mailhelper.ship.every");
const SHIPPED_PATH: &str = "skills/triage-inbox/SKILL.md";
const NO_NEEDS_FILE: &str = "---\nname: plain-advice\ndescription: Says to read the newest message first.\nversion: 1.0.0\n---\n# Plain advice\n\nRead the newest message first.\n";
const RELAY_SAVE: Name = Name::new("relay.save");
const RELAY_ADMIT: Name = Name::new("relay.admit");
pub(super) const HUB_TAKE_SKILL: Name = Name::new("hubs.take_skill");

struct Caller(Declaration);

impl CompiledBody for Caller {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|decl| &decl.name == name).unwrap();
        let args = || read_input(verb, &cx.place, input).map(|input| input.args);
        let call = if name == &HUB_TAKE_SKILL {
            let take = PortCall::new(HUB_TAKER, HUB_TAKER_TAKE).filled_by(PACK);
            InnerCall::Done(core.call_port(&take, &args()?, None).answered()?)
        } else if name == &SHIP || name == &SET_UP {
            // Shippers predating written_from still send the original four fields.
            let files: Vec<(&str, &[u8])> = vec![];
            let old = (NO_NEEDS_FILE, files, false, Some(SHIPPER));
            core.call_verb(&Name::new("skills.save"), &plain(&old).encode())
        } else {
            let inner = if name == &RELAY_SAVE {
                verbs::SAVE
            } else {
                verbs::ADMIT
            };
            core.call_verb(&inner, &frame(args()?))
        };
        match call {
            InnerCall::Done(output) => Ok(Answer {
                output,
                ..Answer::default()
            }),
            InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) => Ok(Answer::default()),
            InnerCall::Refused(refusal) => Err(refusal),
        }
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn caller(
    name: Name,
    rows: Name,
    input: Name,
    output: Name,
    verbs: impl IntoIterator<Item = Name>,
) -> Declaration {
    let mut d = Declaration::new(name, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: rows.clone(),
        guarded: false,
    }];
    d.verbs = verbs
        .into_iter()
        .map(|verb| {
            VerbDecl::write(
                verb,
                input.clone(),
                output.clone(),
                classes::REVERSIBLE_WORK,
                Undo::Unstated,
                std::slice::from_ref(&rows),
            )
        })
        .collect();
    d
}

fn beside(peer: Declaration, skills: impl CompiledBody + Send + Sync + 'static) -> Vault {
    let build = Build::default()
        .with_pack(declaration(), skills)
        .with_pack(peer.clone(), Caller(peer.clone()));
    let mut vault = Vault::open(build);
    vault.install(&declaration());
    vault.install(&peer);
    vault
}

fn relay() -> Vault {
    let any = Name::new("relay.form.any");
    let mut d = caller(
        Name::new("relay"),
        Name::new("relay.rows"),
        any.clone(),
        any,
        [RELAY_SAVE, RELAY_ADMIT],
    );
    d.grant_asked.powers = [verbs::SAVE, verbs::ADMIT, powers::READ].into();
    beside(d, body())
}

fn shipper() -> Vault {
    let any = Name::new("mailhelper.form.any");
    let mut d = caller(
        SHIPPER,
        Name::new("mailhelper.rows"),
        any.clone(),
        any,
        [SET_UP, SHIP],
    );
    d.files = vec![FileDecl::of(SHIPPED_PATH, NO_NEEDS_FILE.as_bytes())];
    let daily = Trigger::Every {
        period_ms: 86_400_000,
        first: None,
    }
    .to_value();
    let key = KeyDecl::new(SHIP_EVERY, daily.clone(), daily, CompareRule::NotComparable);
    d.keys = vec![key.on_change(ChangeHook {
        jobs_armed_again: vec![SHIP],
        waits_cleared: vec![],
    })];
    d.jobs = vec![
        JobDecl::new(SHIP, When::Setting(SHIP_EVERY))
            .on_the_home_machine()
            .may_be_taken_again(),
    ];
    d.grant_asked.powers = [SHIP, Name::new("skills.save"), powers::READ].into();
    d.words.role_presets = vec![RolePreset {
        role: roles::MEMBER,
        powers: vec![SET_UP],
    }];
    beside(d, body())
}

pub(super) fn with_hub(skills: impl CompiledBody + Send + Sync + 'static) -> Vault {
    let mut d = caller(
        Name::new("hubs"),
        Name::new("hubs.rows"),
        form::FETCHED,
        form::TAKEN,
        [HUB_TAKE_SKILL],
    );
    let op = PortOperation::new(HUB_TAKER_TAKE, Reach::Inside, form::FETCHED, form::TAKEN);
    d.ports_offered = vec![PortDecl::new(HUB_TAKER, form::FETCHED, form::TAKEN).with(op)];
    d.verbs[0] = d.verbs[0].clone().calling(HUB_TAKER, HUB_TAKER_TAKE);
    beside(d, skills)
}

pub(super) fn package(name: &str, description: &str, version: &str) -> Fetched {
    let text = format!(
        "---\nname: {name}\ndescription: {description}\nversion: {version}\n---\n# {name}\nFollow carefully.\n"
    );
    Fetched {
        kind: kinds::SKILL,
        bytes: text.into_bytes(),
        files: vec![],
        content_hash: "a".repeat(64),
        hub_ref: format!("quill:skills/{name}"),
        trust: HubTrust::Community,
        scan: None,
        advisory_ids: vec![],
        expected: Some(ExpectedPackage {
            name: name.into(),
            description: description.into(),
            version: Some(version.into()),
        }),
    }
}

fn clean(name: &str, version: &str) -> SaveArgs {
    save_args(format!(
        "---\nname: {name}\ndescription: Sorts mail.\nversion: {version}\n---\nSort the newest ten.\n"
    ))
}

#[test]
fn a_body_save_with_code_over_a_protected_name_or_shipped_waits_as_a_candidate() {
    let mut v = relay();
    v.put_setting(keys::PROTECTED_AGENT_ADMIT, Value::Bool(false));
    let mut args = clean("sort-receipts", "1.0.0");
    args.files.push(FilePart {
        path: "scripts/sort.sh".into(),
        bytes: b"sort\n".to_vec(),
    });
    let nested: Saved = v.owner(RELAY_SAVE, &args, home());
    assert_eq!((nested.state, nested.wrote), (SkillState::Candidate, true));
    args.file = clean("sort-receipts", "1.0.1").file;
    let own: Saved = v.owner(verbs::SAVE, &args, home());
    assert_eq!(own.state, SkillState::InUse);
    let protected = SaveArgs {
        protected: true,
        ..clean("triage-inbox", "1.0.0")
    };
    let marked: Saved = v.owner(verbs::SAVE, &protected, home());
    let over: Saved = v.owner(RELAY_SAVE, &clean("triage-inbox", "1.0.1"), home());
    assert_eq!(over.state, SkillState::Candidate);
    assert_eq!(get(&mut v, marked.skill).seen.state, SkillState::InUse);

    let mut shipped = shipper();
    let (_, refusals) = shipped.confirm_every_open_ask();
    assert!(refusals.is_empty(), "{refusals:?}");
    let args = ListArgs {
        states: vec![SkillState::Candidate, SkillState::InUse],
        ..Default::default()
    };
    let seen: Vec<SkillSeen> = shipped.owner(verbs::LIST, &args, proofs_host::log_place());
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].state, SkillState::Candidate);
    assert_eq!(seen[0].origin, Origin::Shipped { pack: SHIPPER });
}

#[test]
fn an_admit_a_body_makes_inside_a_persons_act_is_no_persons_decision() {
    let mut v = relay();
    hold_code(&mut v);
    let mut args = save_args(skill_file("triage-inbox", "Run the script."));
    args.files.push(FilePart {
        path: "scripts/sort.sh".into(),
        bytes: b"sort\n".to_vec(),
    });
    let candidate: Saved = v.owner(verbs::SAVE, &args, home());
    assert_eq!(candidate.state, SkillState::Candidate);
    let input = version(candidate.skill);
    let answer = v.owner_answer(RELAY_ADMIT, &input, home());
    assert_eq!(v.settled(answer).unwrap_err().0.word, words::WRITER_ADMITS);
    assert_eq!(
        get(&mut v, candidate.skill).seen.state,
        SkillState::Candidate
    );
    let own: Moved = v.owner(verbs::ADMIT, &input, home());
    assert_eq!(own.state, SkillState::InUse);
}

#[test]
fn skill_save_trips_secret_scan_and_hubs_taker_enforces_advisory_ask() {
    let (send, seen) = mpsc::channel();
    let observer = overlaid(
        &declaration(),
        body(),
        move |inner, verb, cx, view, bytes, core| {
            Some(inner.call(verb, cx, view, bytes, core).inspect(|answer| {
                if [verbs::SAVE, verbs::TAKE_FETCHED, verbs::FROM_TALK].contains(verb) {
                    send.send((verb.clone(), answer.ends_in.clone(), answer.output.clone()))
                        .unwrap();
                }
            }))
        },
    );
    let mut v = with_hub(observer);
    let candidate = |expected| {
        let (verb, word, out) = seen
            .try_recv()
            .expect("pack returned before the Gate refused");
        assert_eq!(
            (verb, word),
            (expected, Some(receipt_words::CANDIDATE_ON_HIT))
        );
        out
    };
    let secret = format!("sk-{}", "a1B2c3D4".repeat(6));
    let talk = FromTalkArgs {
        messages: vec![v.keep_record("Use a private key.", home())],
        file: Some(skill_file("leaky", &format!("Key: {secret}"))),
        ..Default::default()
    };
    refused(v.owner_answer(verbs::FROM_TALK, &talk, home()));
    let proposal: FromTalkSaved = decode(&candidate(verbs::FROM_TALK));
    assert_eq!(proposal.saved.state, SkillState::Candidate);
    assert!(proposal.saved.hits > 0);

    let base = package("heron-count", "Counts herons.", "1.2.0");
    for side in [false, true] {
        let mut args = save_args(String::from_utf8(base.bytes.clone()).unwrap());
        if side {
            args.files.push(FilePart {
                path: "notes/env.txt".into(),
                bytes: format!("OPENAI={secret}\n").into_bytes(),
            });
        } else {
            args.file.push_str(&format!("Key: {secret}\n"));
        }
        refused(v.owner_answer(verbs::SAVE, &args, home()));
        let saved: Saved = decode(&candidate(verbs::SAVE));
        assert_eq!((saved.state, saved.hits), (SkillState::Candidate, 1));
    }
    assert!(list(&mut v, &[SkillState::InUse, SkillState::Candidate]).is_empty());

    let mut wrong = base.clone();
    wrong.kind = Name::new("agentdef.definition");
    let refusal = refused(v.owner_answer(HUB_TAKE_SKILL, &wrong, home()));
    assert_eq!(refusal.word, words::INPUT_UNREADABLE);
    let expected = base.expected.clone().unwrap();
    for drift in [
        ExpectedPackage {
            name: "other".into(),
            ..expected.clone()
        },
        ExpectedPackage {
            description: "Different.".into(),
            ..expected.clone()
        },
        ExpectedPackage {
            version: Some("9.9.9".into()),
            ..expected
        },
    ] {
        let request = Fetched {
            expected: Some(drift),
            ..base.clone()
        };
        let denial = refused(v.owner_answer(HUB_TAKE_SKILL, &request, home()));
        assert_eq!(denial.word, words::FILE_UNREADABLE);
        assert!(denial.why.contains("drift"), "{denial}");
    }
    for side in [false, true] {
        let mut req = base.clone();
        req.scan = Some(StaticScan {
            verdict: ScanVerdict::Clean,
            risk: ScanRisk::None,
            governance: ScanGovernance::Recommended,
        });
        let line = format!("TOKEN={secret}\n").into_bytes();
        if side {
            req.files.push(PackageFile {
                path: "notes/key.txt".into(),
                content: line,
            });
        } else {
            req.bytes.extend(line);
        }
        refused(v.owner_answer(HUB_TAKE_SKILL, &req, home()));
        assert_eq!(
            decode::<Taken>(&candidate(verbs::TAKE_FETCHED)).state,
            receipt_words::CANDIDATE
        );
        assert!(list(&mut v, &[SkillState::InUse, SkillState::Candidate]).is_empty());
    }
    let mut risky = package("risky-hub", "Flagged by hub.", "1.0.0");
    risky.scan = Some(StaticScan {
        verdict: ScanVerdict::Suspicious,
        risk: ScanRisk::High,
        governance: ScanGovernance::Discouraged,
    });
    let mut advised = package("advised-skill", "Has advisory.", "1.0.0");
    advised.advisory_ids.push("GHSA-jf85-cpcp-j695".into());
    for (mut req, word, state) in [
        (risky, receipt_words::CANDIDATE, SkillState::Candidate),
        (advised, receipt_words::CANDIDATE, SkillState::Candidate),
        (base, receipt_words::ADMITTED, SkillState::InUse),
    ] {
        if !req.advisory_ids.is_empty() {
            v.put_setting(keys::FIT_ADVISORY_ASK, Value::Bool(true));
        }
        req.hub_ref = "quill:skills/heron-count".into();
        let taken: Taken = v.owner(HUB_TAKE_SKILL, &req, home());
        assert_eq!(taken.state, word);
        let got = get(&mut v, taken.version).seen;
        assert_eq!(got.state, state);
        assert_eq!(
            got.origin,
            Origin::FromHub {
                hub_ref: req.hub_ref
            }
        );
        let identity = req.expected.unwrap();
        assert_eq!(got.name, identity.name);
        assert_eq!(got.version, identity.version.unwrap());
    }
}
