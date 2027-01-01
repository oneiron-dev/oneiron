//! A local seat change must sign with the carrier's key, including through a nested call.
//! A remote carrier cannot borrow the Owner's key.

use crate::laboratory::*;
use crate::limits::{key_power, set_limits};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::{ProofKind, Reply, classes};
use core_decls::grant::{Holder, Reach, pack_holder, powers};
use core_decls::setting::{
    CompareRule, KEY_MODEL_ROLES, KeyDecl, PlaceKind, SeatSlotChange, SeatSlotDone,
    SeatSlotPrevious::{self, Offers, RoleAbsent, SlotAbsent},
    SeatSlotWrite, SetBy, SettingPlace, Slot, SlotRevision, SlotStanding, SlotValue, Source,
    VERB_READ_SLOT, VERB_SEAT_SLOT, Value, ValueInForce,
};
use core_gate::CallAnswer;
use core_gate::core_body::part_a::setting::{self, MarkMove};
use core_gate::core_body::part_b::{checkin, people};
use core_gate::open::vault_place;
use core_gate::words::{NO_KEY_HERE, STALE};
use core_grant::{LimitKind, words::MISSING_POWER};
use core_pack_api::{
    ActInput, Answer, BodyForm, Declaration, EffectDecl, GrantAsked, Undo, VerbDecl, Version,
};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{PersonId, PersonKind};
use core_rows::scope::Place;
use core_rows::store::View;
use core_secret::{KeyHandle, Keystore, PublicKey, Signature};
use core_setting::{ACT_SET, SettingActPayload, SlotId, SlotWrite, words::RISKY_NEEDS_OWNER};
use core_vault::{ActId, log};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const PACK_MODEL: Name = Name::new("model");
const PACK_TRAIN: Name = Name::new("train");

const VERB_MODEL_PING: Name = Name::new("model.ping");
const READ: Name = Name::new("train.seat_read");
const REPLACE: Name = Name::new("train.seat_replace");
const UNDO: Name = Name::new("train.seat_undo");
const RAW_SET: Name = Name::new("train.raw_set");
const RAW_CLEAR: Name = Name::new("train.raw_clear");

const EFFECT_SEAT: Name = Name::new("train.seat_effect");
const WORD_BAD_INPUT: Name = Name::new("train.bad_input");

const TRAIN: [Name; 5] = [READ, REPLACE, UNDO, RAW_SET, RAW_CLEAR];

#[derive(Serialize, Deserialize)]
struct Replace {
    place: SettingPlace,
    role: String,
    offers: Vec<String>,
    // None exercises a nested read of the current revision. Some forwards even stale heads.
    observed_heads: Option<Vec<Id>>,
}

fn model() -> Pack {
    let mut d = Declaration::new(PACK_MODEL, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.verbs.push(VerbDecl::read(
        VERB_MODEL_PING,
        Name::new("model.ping_in"),
        Name::new("model.ping_out"),
    ));
    // Exact `model.roles` declaration shape from `pack-model-routing`.
    let empty = Value::Map(BTreeMap::new());
    d.keys.push(
        KeyDecl::new(
            KEY_MODEL_ROLES,
            empty.clone(),
            empty,
            CompareRule::NotComparable,
        )
        .at(&[
            PlaceKind::Vault,
            PlaceKind::Project,
            PlaceKind::Person,
            PlaceKind::Machine,
        ]),
    );

    pack_of(d, |_| Ok(Answer::default()))
}

fn train() -> Pack {
    let mut d = Declaration::new(PACK_TRAIN, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects.push(EffectDecl {
        name: EFFECT_SEAT,
        guarded: false,
    });
    d.words.error_words = vec![WORD_BAD_INPUT];
    d.verbs.push(VerbDecl::read(
        READ,
        Name::new("train.seat_read_in"),
        Name::new("train.seat_read_out"),
    ));

    for (verb, undo) in [
        (REPLACE, UNDO),
        (UNDO, REPLACE),
        (RAW_SET, RAW_CLEAR),
        (RAW_CLEAR, RAW_SET),
    ] {
        d.verbs.push(VerbDecl::write(
            verb.clone(),
            Name::parse(&format!("{verb}_in")).unwrap(),
            Name::parse(&format!("{verb}_out")).unwrap(),
            classes::REVERSIBLE_WORK,
            Undo::ByVerb { verb: undo },
            &[EFFECT_SEAT],
        ));
    }
    d.grant_asked = GrantAsked {
        powers: [setting::SET, powers::READ].into(),
    };
    pack_of(d, |run| {
        let read = |place| {
            let slot = Slot {
                key: KEY_MODEL_ROLES,
                place,
            };
            run.relay(&VERB_READ_SLOT, &plain_input(&slot).encode())
        };
        if *run.verb == READ {
            read(run.args())
        } else if *run.verb == REPLACE {
            let Replace {
                place,
                role,
                offers,
                observed_heads,
            } = run.args();
            let seen = match observed_heads {
                Some(heads) => heads,
                None => decode::<SlotRevision>(&read(place)?.output).heads,
            };
            let req = SeatSlotWrite {
                place,
                role,
                seen,
                change: SeatSlotChange::Replace(offers),
            };
            run.relay(&VERB_SEAT_SLOT, &plain_input(&req).encode())
        } else {
            let verb = if *run.verb == UNDO {
                VERB_SEAT_SLOT
            } else if *run.verb == RAW_SET {
                setting::SET
            } else if *run.verb == RAW_CLEAR {
                setting::CLEAR
            } else {
                return Err(Refusal::new(
                    WORD_BAD_INPUT,
                    format!("unknown verb {}", run.verb),
                ));
            };
            let args = decode::<ActInput>(run.input).args;
            let raw = ActInput {
                args,
                ..ActInput::default()
            };
            run.relay(&verb, &raw.encode())
        }
    })
}

fn vault() -> Lab {
    let packs = [model(), train()];
    let mut lab = Lab::bare(Rooting::Rooted, packs.to_vec());
    for pack in packs {
        lab.install_without_tick(&pack.0);
        lab.tick_ok();
    }
    assert!(lab.gate.folded.rooted);
    lab
}

struct Carrier {
    person: PersonId,
    key: KeyHandle,
    public: PublicKey,
    remote: Option<Keystore>,
}

impl Carrier {
    fn key(lab: &mut Lab, person: PersonId, mut remote: Option<Keystore>) -> (Self, Signature) {
        let vault = lab.gate.folded.vault.vault();
        let keys = remote.as_mut().unwrap_or(&mut lab.gate.keystore);
        let key = keys.generate();
        let public = keys.public(&key).unwrap();
        let msg = possession_message(vault, person, public, KeyClass::Device);
        let proof = keys.sign(&key, PURPOSE_KEY_POSSESSION, &msg).unwrap();
        (
            Self {
                person,
                key,
                public,
                remote,
            },
            proof,
        )
    }

    fn local(lab: &mut Lab, label: &str) -> Self {
        Self::enrol(lab, label, None)
    }

    fn enrol(lab: &mut Lab, label: &str, remote: Option<Keystore>) -> Self {
        let invite = invitation(label, PersonKind::Human, false, 1_000_000);
        let invited: people::Invited = lab.read(OWNER, people::INVITE, &invite);
        let person: PersonId = lab.read(
            OWNER,
            people::ACCEPT,
            &people::InvitationArgs {
                invitation: invited.invitation,
            },
        );
        assert_eq!(person, invited.person);
        let (carrier, proof) = Self::key(lab, person, remote);
        lab.owner(
            people::ENROL_KEY,
            &people::EnrolKeyArgs {
                person,
                key: carrier.public,
                class: KeyClass::Device,
                possession: Some(proof),
            },
        );
        lab.gate.keystore.save().unwrap();
        assert!(!lab.gate.is_owner_person(person.0));
        carrier
    }

    fn holder(&self) -> Holder {
        Holder::person(self.person)
    }

    // Do not complete a further signing round. The Gate may only use a key on this machine.
    fn call(&self, lab: &mut Lab, place: Place, verb: Name, args: &impl Serialize) -> CallAnswer {
        let mut req = lab.request_at(verb, args, place);
        let t = lab.next();
        let keys = self.remote.as_ref().unwrap_or(&lab.gate.keystore);
        req.presented = key_proof(keys, &self.key, &lab.gate, req.call, t);
        lab.gate.call(req, t)
    }

    fn in_force(&self, lab: &mut Lab, place: Place) -> ValueInForce {
        done_as(self.call(lab, place, setting::READ, &KEY_MODEL_ROLES))
    }
}

// A second Owner lets us limit one of them without locking out the last Owner.
fn second_owner(lab: &mut Lab) -> Carrier {
    let joined = lab.let_in("Owner2", &[]);
    let (carrier, proof) = Carrier::key(lab, joined.person, None);
    lab.enroll_owner_key(&joined, carrier.public, proof);
    lab.gate.keystore.save().unwrap();
    assert!(lab.gate.is_owner_person(joined.person.0));
    let people = &lab.gate.folded.people;
    assert!(people.key_record(&carrier.public).unwrap().owner_grade);
    carrier
}

#[derive(Clone, Copy)]
struct Seat {
    slot: SettingPlace,
    place: Place,
}

impl Seat {
    fn project(lab: &mut Lab, name: &str) -> Self {
        let (project, place) = lab.start_project(name, Some(lab.owner));
        Self {
            slot: SettingPlace::Project(project.0),
            place,
        }
    }
    fn heads(self, lab: &Lab) -> Vec<Id> {
        lab.gate.folded.setting.heads(&SlotId {
            key: KEY_MODEL_ROLES,
            place: self.slot,
        })
    }
    fn revision(self, lab: &mut Lab, who: &Carrier) -> SlotRevision {
        let rev: SlotRevision = done_as(who.call(lab, self.place, READ, &self.slot));
        assert_eq!(rev.heads, self.heads(lab));
        rev
    }
    fn replace(
        self,
        lab: &mut Lab,
        who: &Carrier,
        role: &str,
        offers: &[&str],
        observed_heads: Option<Vec<Id>>,
    ) -> CallAnswer {
        let args = Replace {
            place: self.slot,
            role: role.into(),
            offers: offers.iter().map(|s| s.to_string()).collect(),
            observed_heads,
        };
        who.call(lab, self.place, REPLACE, &args)
    }
    fn restore(
        self,
        lab: &mut Lab,
        who: &Carrier,
        role: &str,
        seen: Vec<Id>,
        previous: SeatSlotPrevious,
    ) -> CallAnswer {
        let write = SeatSlotWrite {
            place: self.slot,
            role: role.into(),
            seen,
            change: SeatSlotChange::Restore(previous),
        };
        who.call(lab, self.place, UNDO, &write)
    }
    fn edit(self, lab: &mut Lab, who: &Carrier, role: &str, offers: &[&str]) -> SeatSlotDone {
        signed(self.replace(lab, who, role, offers, None))
    }
    fn reject(self, lab: &mut Lab, who: &Carrier, seen: Vec<Id>, word: Name) {
        let before = log::heads(&lab.rows());
        assert_eq!(
            refused(self.replace(lab, who, "chat", &["blocked"], Some(seen))).word,
            word
        );
        assert_eq!(log::heads(&lab.rows()), before);
    }
}

#[track_caller]
fn signed(ans: CallAnswer) -> SeatSlotDone {
    let write: SeatSlotDone = done_as(ans);
    assert!(write.signed);
    assert_eq!(write.heads.len(), 1);
    write
}

fn check_act(lab: &Lab, who: &Carrier, write: &SeatSlotDone, expected: SlotWrite) {
    let act = log::act(&lab.rows(), &ActId(write.heads[0])).unwrap();
    assert_eq!(act.body.kind, ACT_SET);
    assert_eq!(act.body.signer, who.public);
    assert_ne!(
        Some(act.body.signer),
        lab.gate
            .signing_key
            .and_then(|k| lab.gate.keystore.public(&k))
    );
    assert_eq!(act.body.actor, None);
    assert_eq!(
        SettingActPayload::decode(&act.body.payload).unwrap().writes,
        vec![expected]
    );
}

fn risky(lab: &mut Lab) {
    lab.owner(
        setting::MOVE_MARK,
        &MarkMove {
            key: KEY_MODEL_ROLES,
            to: SetBy::Risky,
        },
    );
}

fn map_of(entries: &[(&str, &[&str])]) -> Value {
    Value::Map(
        entries
            .iter()
            .map(|(role, offers)| {
                (
                    (*role).to_string(),
                    Value::List(
                        offers
                            .iter()
                            .map(|o| Value::Text((*o).to_string()))
                            .collect(),
                    ),
                )
            })
            .collect(),
    )
}

#[test]
fn signed_seat_slot() {
    let mut lab = vault();
    let project = Seat::project(&mut lab, "train-lab");
    let vault = Seat {
        place: vault_place(),
        slot: SettingPlace::Vault,
    };
    let initial = map_of(&[("chat", &["vault-chat-v1"]), ("code", &["vault-code-v1"])]);
    let seed = SlotValue {
        key: KEY_MODEL_ROLES,
        place: vault.slot,
        value: initial.clone(),
    };
    let (out, receipt) = done(lab.call(OWNER, setting::SET, &seed));
    let _: setting::Change = decode(&out);
    assert_eq!(receipt.acts.len(), 1);
    let original = receipt.acts[0].0;
    let owner_key = lab
        .gate
        .keystore
        .public(&lab.gate.signing_key.unwrap())
        .unwrap();
    let bob = Carrier::local(&mut lab, "Bob");
    lab.give(bob.holder(), &[setting::SET, powers::READ]);
    lab.give_at(bob.holder(), &TRAIN, project.place);
    assert_ne!(bob.public, owner_key);
    assert!(!lab.gate.is_owner_person(bob.person.0));
    assert_eq!(
        lab.gate
            .signing_key
            .and_then(|k| lab.gate.keystore.public(&k)),
        Some(owner_key)
    );

    let inherited = |lab: &mut Lab| {
        let read = bob.in_force(lab, project.place);
        assert_eq!(read.source, Source::Row(vault.slot));
        assert_eq!(read.value, initial);
    };
    inherited(&mut lab);
    let empty = project.revision(&mut lab, &bob);
    assert_eq!(empty.value, None);
    assert_eq!(empty.standing, SlotStanding::Empty);
    assert!(empty.heads.is_empty());

    let changed = project.edit(&mut lab, &bob, "chat", &["trained-chat-v2"]);
    let edited = map_of(&[("chat", &["trained-chat-v2"])]);
    assert_eq!(changed.place, project.slot);
    assert_eq!(changed.role, "chat");
    assert_eq!(changed.previous, SlotAbsent);
    check_act(
        &lab,
        &bob,
        &changed,
        SlotWrite::set(KEY_MODEL_ROLES, project.slot, &edited, vec![]),
    );
    let read = bob.in_force(&mut lab, project.place);
    assert_eq!(read.value, edited);
    assert_eq!(read.source, Source::Row(project.slot));
    assert_eq!(read.standing, SlotStanding::Settled);
    assert_eq!(bob.in_force(&mut lab, vault.place).value, initial);
    let rev = project.revision(&mut lab, &bob);
    assert_eq!(rev.value, Some(edited));
    assert_eq!(rev.standing, SlotStanding::Settled);
    assert_eq!(rev.heads, changed.heads);

    let before = log::heads(&lab.rows());
    for seen in [vec![], vec![changed.heads[0]; 2]] {
        let answer = project.restore(&mut lab, &bob, "chat", seen, SlotAbsent);
        assert_eq!(refused(answer).word, STALE);
        assert_eq!(log::heads(&lab.rows()), before);
    }
    let undone = signed(project.restore(&mut lab, &bob, "chat", rev.heads, changed.previous));
    assert_eq!(
        undone.previous,
        Offers(vec![Value::Text("trained-chat-v2".into())])
    );
    check_act(
        &lab,
        &bob,
        &undone,
        SlotWrite::clear(KEY_MODEL_ROLES, project.slot, changed.heads),
    );
    let mut lab = lab.reopen();
    assert!(lab.gate.folded.rooted);
    let row = core_setting::value_row_key(&KEY_MODEL_ROLES, &project.slot);
    assert!(lab.rows().get(&row).is_none());
    let cleared = project.revision(&mut lab, &bob);
    assert_eq!(cleared.value, None);
    assert_eq!(cleared.standing, SlotStanding::Settled);
    assert_eq!(cleared.heads, undone.heads);
    inherited(&mut lab);
    project.reject(&mut lab, &bob, vec![], STALE);
    vault.reject(&mut lab, &bob, vec![original], MISSING_POWER);

    lab.give(bob.holder(), &TRAIN);
    let rev = vault.revision(&mut lab, &bob);
    assert_eq!(rev.value, Some(initial.clone()));
    assert_eq!(rev.heads, vec![original]);
    let offers = ["vault-chat-v2", "vault-chat-fallback"];
    let changed = vault.edit(&mut lab, &bob, "chat", &offers);
    assert_eq!(
        changed.previous,
        Offers(vec![Value::Text("vault-chat-v1".into())])
    );
    let merged = map_of(&[("chat", &offers), ("code", &["vault-code-v1"])]);
    check_act(
        &lab,
        &bob,
        &changed,
        SlotWrite::set(KEY_MODEL_ROLES, vault.slot, &merged, rev.heads),
    );
    let rev = vault.revision(&mut lab, &bob);
    assert_eq!(rev.value, Some(merged));
    assert_eq!(rev.heads, changed.heads);
    let vault_undo = signed(vault.restore(&mut lab, &bob, "chat", rev.heads, changed.previous));
    let mut lab = lab.reopen();
    assert!(lab.gate.folded.rooted);
    let rev = vault.revision(&mut lab, &bob);
    assert_eq!(rev.value, Some(initial.clone()));
    assert_eq!(rev.heads, vault_undo.heads);
    assert_eq!(bob.in_force(&mut lab, vault.place).value, initial);

    let chat = project.edit(&mut lab, &bob, "chat", &["concurrent-chat"]);
    let code = project.edit(&mut lab, &bob, "code", &["concurrent-code"]);
    assert_eq!(chat.previous, SlotAbsent);
    assert_eq!(code.previous, RoleAbsent);
    let both = project.revision(&mut lab, &bob);
    assert_eq!(
        both.value,
        Some(map_of(&[
            ("chat", &["concurrent-chat"]),
            ("code", &["concurrent-code"])
        ]))
    );
    let drop_chat = signed(project.restore(&mut lab, &bob, "chat", both.heads, SlotAbsent));
    let keep_code = project.revision(&mut lab, &bob);
    assert_eq!(
        keep_code.value,
        Some(map_of(&[("code", &["concurrent-code"])]))
    );
    assert_eq!(keep_code.heads, drop_chat.heads);
    let drop_code = signed(project.restore(&mut lab, &bob, "code", keep_code.heads, SlotAbsent));
    let cleared = project.revision(&mut lab, &bob);
    assert_eq!(cleared.value, None);
    assert_eq!(cleared.heads, drop_code.heads);

    let personal = Seat {
        slot: SettingPlace::Person(bob.person.0),
        place: vault.place,
    };
    let seed = SeatSlotWrite {
        place: personal.slot,
        role: "chat".into(),
        seen: vec![],
        change: SeatSlotChange::Restore(RoleAbsent),
    };
    signed(bob.call(&mut lab, vault.place, VERB_SEAT_SLOT, &seed));
    let changed = personal.edit(&mut lab, &bob, "chat", &["person-chat"]);
    assert_eq!(changed.previous, RoleAbsent);
    let heads = personal.revision(&mut lab, &bob).heads;
    signed(personal.restore(&mut lab, &bob, "chat", heads, RoleAbsent));
    let mut lab = lab.reopen();
    assert!(lab.gate.folded.rooted);
    let read = bob.in_force(&mut lab, vault.place);
    assert_eq!(read.value, map_of(&[]));
    assert_eq!(read.source, Source::Row(personal.slot));

    let raw = SlotValue {
        key: KEY_MODEL_ROLES,
        place: project.slot,
        value: map_of(&[("chat", &["raw-should-fail"])]),
    };
    let slot = Slot {
        key: KEY_MODEL_ROLES,
        place: project.slot,
    };
    assert_eq!(
        refused(bob.call(&mut lab, project.place, RAW_SET, &raw)).word,
        NO_KEY_HERE
    );
    assert_eq!(
        refused(bob.call(&mut lab, project.place, RAW_CLEAR, &slot)).word,
        NO_KEY_HERE
    );
    let wrong = Seat {
        slot: vault.slot,
        place: project.place,
    };
    wrong.reject(
        &mut lab,
        &bob,
        vault_undo.heads,
        core_gate::core_body::part_a::words::OUTSIDE_THE_PLACE,
    );
    let carol = Carrier::local(&mut lab, "Carol");
    lab.give(carol.holder(), &[powers::READ, REPLACE]);
    let dave = Carrier::local(&mut lab, "Dave");
    lab.give_at(
        dave.holder(),
        &[powers::READ, REPLACE, setting::SET],
        project.place,
    );
    for who in [&carol, &dave] {
        project.reject(&mut lab, who, cleared.heads.clone(), MISSING_POWER);
    }
    let eve = Carrier::enrol(&mut lab, "Eve", Some(Keystore::in_memory()));
    lab.give(eve.holder(), &[powers::READ, REPLACE, setting::SET]);
    project.reject(&mut lab, &eve, cleared.heads.clone(), NO_KEY_HERE);
    risky(&mut lab);
    for seen in [cleared.heads, vec![]] {
        project.reject(&mut lab, &bob, seen, RISKY_NEEDS_OWNER);
    }
}

#[derive(Clone, Copy)]
enum Route<'a> {
    Pack(&'a Carrier),
    Direct(&'a Carrier),
}

impl<'a> Route<'a> {
    fn carrier(self) -> &'a Carrier {
        match self {
            Self::Pack(c) | Self::Direct(c) => c,
        }
    }

    fn write(self, lab: &mut Lab, seat: Seat, offer: &str, seen: Option<Vec<Id>>) -> CallAnswer {
        match self {
            Self::Pack(who) => seat.replace(lab, who, "chat", &[offer], seen),
            Self::Direct(who) => {
                let edit = SeatSlotWrite {
                    place: seat.slot,
                    role: "chat".into(),
                    seen: seen.unwrap_or_else(|| seat.heads(lab)),
                    change: SeatSlotChange::Replace(vec![offer.into()]),
                };
                who.call(lab, seat.place, VERB_SEAT_SLOT, &edit)
            }
        }
    }

    fn land(self, lab: &mut Lab, seat: Seat) {
        let before = log::heads(&lab.rows());
        let offer = format!("seat-{}", lab.clock);
        match (self, self.write(lab, seat, &offer, None)) {
            (Self::Direct(who), CallAnswer::Held { held, .. }) => {
                let row = lab.pending(held);
                let yes = checkin::AnswerArgs {
                    ask: row.ask,
                    effect: row.effect,
                    reply: Reply::ApproveOnce,
                    proof: ProofKind::HolderKey,
                };
                done(who.call(lab, vault_place(), checkin::ANSWER, &yes));
                lab.tick_ok();
            }
            (_, answer) => {
                signed(answer);
            }
        }
        let read = self.carrier().in_force(lab, seat.place);
        assert_eq!(read.source, Source::Row(seat.slot));
        assert_eq!(read.standing, SlotStanding::Settled);
        assert_eq!(read.value, map_of(&[("chat", &[&offer])]));
        assert_ne!(log::heads(&lab.rows()), before);
    }
}

fn check_limit(
    lab: &mut Lab,
    writer: Route,
    [a, b]: [Seat; 2],
    reach: Reach,
    kind: LimitKind,
    word: Name,
) {
    let issued = lab.block(writer.carrier().holder(), reach, kind);
    let before = log::heads(&lab.rows());
    let mut revisions = vec![a.heads(lab)];
    if word == RISKY_NEEDS_OWNER {
        // Risk is checked before freshness, so stale input cannot reveal a revision.
        revisions.push(vec![]);
    }
    for seen in revisions {
        let answer = writer.write(lab, a, "blocked", Some(seen));
        assert_eq!(refused(answer).word, word);
        assert_eq!(log::heads(&lab.rows()), before);
    }
    if reach == Reach::At(a.place) {
        writer.land(lab, b);
    }
    lab.release(issued);
    writer.land(lab, a);
}

#[test]
fn signed_seat_slot_honors_active_limits_before_signing() {
    let mut lab = vault();
    let a = Seat::project(&mut lab, "seat-limit-a");
    let b = Seat::project(&mut lab, "seat-limit-b");
    let power = key_power(KEY_MODEL_ROLES);
    let owner = second_owner(&mut lab);
    let bob = Carrier::local(&mut lab, "BobLimit");
    let carol = Carrier::local(&mut lab, "CarolLimit");
    let mut powers = vec![powers::READ, READ, REPLACE, setting::SET];
    lab.give(bob.holder(), &powers);
    powers.push(power.clone());
    lab.give(carol.holder(), &powers);
    lab.give(pack_holder(&PACK_TRAIN), std::slice::from_ref(&power));
    let [deny, act, key_only] = set_limits(KEY_MODEL_ROLES);
    let reaches = [Reach::At(a.place), Reach::Vault];
    let member = Route::Pack(&bob);
    let direct = Route::Direct(&owner);
    for seat in [a, b] {
        member.land(&mut lab, seat);
    }
    for reach in reaches {
        for kind in [&deny, &act, &key_only] {
            check_limit(&mut lab, member, [a, b], reach, kind.clone(), MISSING_POWER);
        }
    }
    check_limit(
        &mut lab,
        direct,
        [a, b],
        Reach::At(a.place),
        key_only.clone(),
        MISSING_POWER,
    );

    risky(&mut lab);
    let authorized = Route::Pack(&carol);
    authorized.land(&mut lab, a);
    for reach in reaches {
        for writer in [authorized, direct] {
            check_limit(
                &mut lab,
                writer,
                [a, b],
                reach,
                key_only.clone(),
                RISKY_NEEDS_OWNER,
            );
            for kind in [deny.clone(), act.clone()] {
                check_limit(&mut lab, writer, [a, b], reach, kind, MISSING_POWER);
            }
        }
    }
}
