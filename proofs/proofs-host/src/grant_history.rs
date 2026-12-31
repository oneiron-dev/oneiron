//! A large signed Grant history for tests of the fold and its readers. Fold the same
//! ends from full acts and from id-only parts, as on a checkpoint without end metadata.

use crate::models::{Rows, encode, id, stamp};
use core_grant::fold::{self, DefaultLine, FirstGrants, Give, Lapse, TakeBack, act_kinds};
use core_grant::{
    EndChoice, GrantId, GrantKind, GrantPart, GrantRule, Handed, Holder, ProvedBy, Reach,
    RuleHanded, SignerProves, powers,
};
use core_pack_api::rows::act::FoldRule;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::rows::store::{Row, RowKey};
use core_people::acts::{KIND_PERSON_PUT_OUT, PutOut, PutOutHow};
use core_people::{PeoplePart, PersonId, PersonKind, Rooting};
use core_secret::Keystore;
use core_vault::{ActBody, SignedAct, log};

pub struct GrantHistory {
    pub owner: PersonId,
    pub here: Place,
    pub people: PeoplePart,
    pub folded: GrantPart,
    pub legacy: GrantPart,
    pub log: Rows,
}

/// 2,000 Grants on three reaches: 500 standing, 1,497 ended by one put-out,
/// one taken back twice concurrently, one given up, and one lapsed.
pub fn grant_history() -> GrantHistory {
    let owner = PersonId(id("owner"));
    let member = PersonId(id("member"));
    let out = PersonId(id("out"));
    let mut people = PeoplePart::default();
    let mut keys = Keystore::in_memory();
    let owner_key = keys.generate();
    let member_key = keys.generate();
    for person in [owner, member, out] {
        people.admit(person, PersonKind::Human);
    }
    people.bind_key(owner, keys.public(&owner_key).unwrap());
    people.bind_key(member, keys.public(&member_key).unwrap());
    let sign = |key, kind, payload, seq, parents| {
        let body = ActBody {
            vault: None,
            kind,
            payload,
            signer: keys.public(&key).unwrap(),
            seq,
            parents,
            at: Moment(10 * seq),
            actor: (key == owner_key).then_some(owner.0),
        };
        SignedAct::sign(body, &keys, &key).unwrap()
    };
    let project = |label| Place {
        project: Axis::One(id(label)),
        ..Place::whole_world(id("world"))
    };
    let here = project("here");
    let reaches = [Reach::Vault, Reach::At(here), Reach::At(project("there"))];
    let defaults = (0..1_998)
        .map(|i| DefaultLine {
            holder: Holder::person(if i < 1_497 { out } else { member }),
            role: None,
            powers: [powers::READ].into(),
            reach: reaches[i % reaches.len()],
        })
        .collect();
    let first = sign(
        owner_key,
        act_kinds::FIRST_GRANTS,
        encode(&FirstGrants::of_build(owner, defaults)),
        1,
        vec![],
    );
    let first_id = first.id();
    let give = Give::new(
        Holder::person(member),
        None,
        [powers::READ].into(),
        Reach::Vault,
        GrantKind::OrdinaryEnding {
            end: EndChoice::At(Moment(30)),
        },
    );
    let given = sign(owner_key, act_kinds::GIVE, encode(&give), 2, vec![first_id]);
    let mut folded = GrantPart::default();
    let table = core_grant::default_role_table();
    let chain = Default::default();
    let mut history = Default::default();
    for act in [&first, &given] {
        fold::fold_act(&mut folded, act, &people, &table, &chain, &history).unwrap();
        history.insert(act.id());
    }
    let mut legacy = folded.clone();
    let handed = Handed {
        people: &people,
        role_table: &table,
        chain: &chain,
        history: &history,
        rooting: Rooting::None,
    };
    let (taken, surrendered) = {
        let mut grants = folded
            .all()
            .map(|(g, _)| g)
            .filter(|g| g.holder == Holder::person(member) && g.kind == GrantKind::Ordinary);
        (grants.next().unwrap().id, grants.next().unwrap().id)
    };
    let take = |key, grant, seq| {
        sign(
            key,
            act_kinds::TAKE_BACK,
            encode(&TakeBack { grant }),
            seq,
            vec![given.id()],
        )
    };
    let mut ends = [take(owner_key, taken, 3), take(owner_key, taken, 4)];
    ends.sort_by_key(SignedAct::id);
    let lapse = Lapse {
        grant: GrantId::of(&[&given.id().0.to_stored()]),
    };
    let gave_up = take(member_key, surrendered, 1);
    let expired = sign(
        owner_key,
        act_kinds::LAPSE,
        encode(&lapse),
        5,
        vec![given.id()],
    );
    let mut log = Rows::default();
    let mut record = |act: &SignedAct| {
        log.0.insert(
            RowKey::by_id(log::TABLE_ACT, act.id().0),
            Row::new(
                log::KIND_SIGNED_ACT,
                log::log_place(),
                stamp("end"),
                log::act_row_body(act),
            ),
        );
    };
    for act in [&ends[0], &ends[1], &gave_up, &expired] {
        let proves = SignerProves::Person {
            actor: people.person_of_key(&act.body.signer).unwrap(),
            by: ProvedBy::OwnKey,
            owner_grade: true,
        };
        fold::fold_act_proved(&mut folded, act, &proves, &handed).unwrap();
        GrantRule
            .fold_act(
                &mut legacy,
                &act.parts().unwrap(),
                &RuleHanded {
                    proves: &proves,
                    handed,
                },
            )
            .unwrap();
        record(act);
    }
    let removal = PutOut {
        person: out,
        how: PutOutHow::Remove,
    };
    let removed = sign(
        owner_key,
        KIND_PERSON_PUT_OUT,
        encode(&removal),
        6,
        vec![given.id()],
    );
    fold::holder_went_out_by_act(&mut folded, out, &removed);
    fold::holder_went_out(&mut legacy, out, Some(removed.id()));
    record(&removed);
    GrantHistory {
        owner,
        here,
        people,
        folded,
        legacy,
        log,
    }
}
