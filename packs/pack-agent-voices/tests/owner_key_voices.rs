//! Two verbs of a voice are opened by the Owner: the removal of another person's captured clips, and the drop of a
//! copy the provider cannot tell of. The ordinary removal and drop spend no opening.

#[allow(dead_code)]
#[rustfmt::skip]
#[path = "agent_voices/stand_in_cloner.rs"]
mod stand_in_cloner;

use core_grant::{Holder, Reach};
use core_line::{LineSpec, Unit, UnitClass};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{owner_open_key, powers, roles};
use core_pack_api::rows::scope::Place;
use core_vault::log::log_place;
use pack_agent_voices::forms::*;
use pack_agent_voices::{UNIT_PRICE, body, declaration, verbs, words};
use proofs_host::openings::{Openings, plain};
use proofs_host::{Build, Vault, decode, done, setting_key_power};
use stand_in_cloner::{Answers, ProviderVoice, STAND_IN, TABLE_VOICES, stand_in};
use std::cell::OnceCell;

const PROVIDER: Name = Name::new("example-provider");

fn id(label: &[u8]) -> Id {
    Id::of(Purpose::new("agentvoice.tests"), &[label])
}

fn place() -> Place {
    Place::whole_world(id(b"studio"))
}

fn add(v: &mut Vault, voice: &str, origin: Origin) {
    let clip = Clip {
        media_type: "audio/wav".into(),
        audio: b"RIFF\0\0\0\0WAVEvoice".to_vec(),
        words: "hello".into(),
    };
    let args = RefAdd {
        voice: voice.into(),
        register: "calm".into(),
        origin,
        clips: vec![clip],
    };
    let _: RefAdded = v.owner(verbs::REF_ADD, &args, place());
}

fn remove(voice: &str) -> RefRemove {
    RefRemove {
        voice: voice.into(),
        register: "calm".into(),
    }
}

/// A copy the provider is asked to make, and the arguments of its drop.
fn target(v: &mut Vault, voice: &str) -> TargetDrop {
    let vendor = "studio".into();
    add(v, voice, Origin::Designed { vendor });
    let login = ProviderLogin {
        login: id(b"login"),
        account: id(b"account"),
    };
    let route = ProviderRoute {
        provider: "example-provider".into(),
        codec: "stand-in.clone".into(),
        host: Some("voices.example.com".into()),
        base_path: "/v1".into(),
        login: Some(login),
    };
    let make = TargetMake {
        voice: voice.into(),
        provider: PROVIDER,
        filler: STAND_IN,
        route,
        name: "Guide".into(),
        language: "en".into(),
        include_generated: false,
    };
    let input = ActInput {
        amount: Some(1),
        ..plain(&make)
    };
    let answer = v.owner_frame(verbs::TARGET_MAKE, input, place());
    let seen: TargetStateSeen = decode(&done(answer, &verbs::TARGET_MAKE).0);
    assert_eq!(seen.state, TargetState::Making);
    TargetDrop {
        voice: voice.into(),
        provider: PROVIDER,
    }
}

fn prepare(v: &mut Vault) {
    v.never_ask_for(classes::DELETE_ITEMS);
    let line = LineSpec {
        payer: v.owner_person().id(),
        unit: Unit::new(UnitClass::Credit, UNIT_PRICE),
        place: place(),
        issuer: None,
    };
    let open = Name::new("line.open");
    done(v.owner_answer(open.clone(), &line, log_place()), &open);
}

#[test]
fn owner_key_voices() {
    let (cloner, cloner_body) = stand_in(Answers::NotYetThenCannotTell);
    let singer = OnceCell::new();
    let proved = Openings::of(declaration(), body())
        .beside(cloner, cloner_body)
        .prepared(prepare)
        .ordinary(&[powers::READ], place())
        .role(roles::MEMBER)
        .verb(verbs::REF_REMOVE, words::NOT_SUBJECT, move |v, n| {
            let person = *singer.get_or_init(|| v.let_in("Singer", None).person.id());
            let voice = format!("singer-{n}");
            add(v, &voice, Origin::Captured { person });
            plain(&remove(&voice))
        })
        .open(|_, _, output| assert_eq!(decode::<RefRemoved>(output).clips, 1))
        .verb(verbs::TARGET_DROP, words::CANNOT_TELL, |v, n| {
            plain(&target(v, &format!("copy-{n}")))
        })
        .open(|_, _, output| assert!(!decode::<TargetDropped>(output).asked_provider))
        .hold();

    // The opening in hand, a person removes their own clips and those of nobody under the ordinary Grant alone.
    let (mut v, person) = (proved.vault, proved.person);
    let key = setting_key_power(&owner_open_key(verbs::REF_REMOVE.as_str()).unwrap()).unwrap();
    v.grant(Holder::person(person.person), None, &[key], Reach::Vault);
    for origin in [
        Origin::Captured {
            person: person.person.id(),
        },
        Origin::Generated,
    ] {
        add(&mut v, "own", origin);
        let answer = v.call(
            Some(person.key),
            verbs::REF_REMOVE,
            plain(&remove("own")),
            place(),
        );
        let (_, receipt) = done(answer, &verbs::REF_REMOVE);
        assert_eq!(receipt.under, [proved.base.0]);
    }
}

/// A member drops a copy the provider tells of: one it holds is deleted there, one it does not hold is only cleared.
#[test]
fn a_copy_the_provider_tells_of_is_dropped_without_an_opening() {
    for (answers, held) in [
        (Answers::NotYet, true),
        (Answers::NotYetThenNotThere, false),
    ] {
        let (cloner, cloner_body) = stand_in(answers);
        let build = Build::default()
            .with_pack(declaration(), body())
            .with_pack(cloner.clone(), cloner_body);
        let mut v = Vault::open(build);
        v.install(&declaration());
        v.install(&cloner);
        prepare(&mut v);
        let member = v.let_in("Producer", None);
        v.grant(
            Holder::person(member.person),
            Some(roles::MEMBER),
            &[verbs::TARGET_DROP],
            Reach::Vault,
        );
        let drop = target(&mut v, "guide");
        let dropped: TargetDropped =
            v.done_by(Some(member.key), verbs::TARGET_DROP, &drop, place());
        assert_eq!(
            (dropped.asked_provider, dropped.deleted),
            (held, held.then_some(true))
        );
        assert!(v.rows_of::<ProviderVoice>(&TABLE_VOICES).is_empty());
    }
}
