//! `Openings::hold` checks that each of the nine live federation verbs opens under its own `fed.power.*`
//! Grant power, not a Setting key.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{
    GuestPower, PactEndKind, PactId, PactParty, PactShare, PactTerms, powers,
};
use core_pack_api::rows::scope::Place;
use core_vault::log::log_place;
use pack_vault_federation::forms::*;
use pack_vault_federation::{body, declaration, verbs, words};
use proofs_host::openings::{Openings, plain};
use proofs_host::{Vault, decode, refused};
use std::sync::OnceLock;

fn id(label: &str, n: u32) -> Id {
    Id::of(
        Purpose::new("fed.opening_test"),
        &[label.as_bytes(), &n.to_le_bytes()],
    )
}

/// Terms that show a project of this vault to another one.
fn terms(v: &mut Vault, n: u32) -> PactTerms {
    static PROJECT: OnceLock<Place> = OnceLock::new();
    let place = *PROJECT.get_or_init(|| v.start_project("orchard", log_place().world));
    let party = |label| PactParty {
        vault: id(label, 0),
        key: Vec::new(),
    };
    let share = PactShare {
        place,
        powers: [GuestPower::Read].into(),
    };
    PactTerms::new(
        id("opening", n),
        1,
        (party("near"), [share].into()),
        (party("far"), Default::default()),
    )
}

fn offered(v: &mut Vault, n: u32) -> OfferAnswer {
    let terms = terms(v, n);
    v.owner(verbs::OFFER_MAKE, &OfferArgs { terms }, log_place())
}

fn invite(n: u32) -> InviteRef {
    InviteRef {
        link: id("invite", n),
    }
}

fn link(v: &mut Vault, n: u32) -> LinkArgs {
    static HERE: OnceLock<Id> = OnceLock::new();
    LinkArgs {
        here: *HERE.get_or_init(|| v.let_in("Keeper", None).person.0),
        vault: id("far", 0),
        there: id("there", n),
    }
}

fn linked(v: &mut Vault, n: u32) -> LinkArgs {
    let args = link(v, n);
    let _: LinkAnswer = v.owner(verbs::LINK_PUT, &args, log_place());
    args
}

#[test]
fn owner_key_federation() {
    let closed = words::OWNER_ONLY;
    Openings::of(declaration(), body())
        .ordinary(&[powers::READ, powers::WORK], log_place())
        .prepared(|v| v.never_ask_for(classes::DELETE_ITEMS))
        .verb(verbs::READ, closed.clone(), |v, n| {
            offered(v, n);
            plain(&())
        })
        .open(|_, _, seen| assert!(!decode::<ReadAnswer>(seen).offers.is_empty()))
        .verb(verbs::OFFER_MAKE, closed.clone(), |v, n| {
            plain(&OfferArgs { terms: terms(v, n) })
        })
        .verb(verbs::OFFER_WITHDRAW, closed.clone(), |v, n| {
            plain(&OfferRef {
                offer: offered(v, n).offer,
            })
        })
        .verb(verbs::INVITE_MAKE, closed.clone(), |_, n| plain(&invite(n)))
        .verb(verbs::INVITE_REVOKE, closed.clone(), |v, n| {
            let _: InviteAnswer = v.owner(verbs::INVITE_MAKE, &invite(n), log_place());
            plain(&invite(n))
        })
        .verb(verbs::INVITE_REDEEM, closed.clone(), |v, n| {
            plain(&RedeemArgs {
                link: id("invite of theirs", n),
                terms: terms(v, n),
            })
        })
        .open(|_, frame, kept| {
            let asked: RedeemArgs = decode(&frame.args);
            let kept: OfferAnswer = decode(kept);
            assert_eq!(kept.origin, OfferOrigin::UnverifiedLink(asked.link));
        })
        .verb(verbs::LINK_PUT, closed.clone(), |v, n| plain(&link(v, n)))
        .verb(verbs::LINK_CONFIRM, closed.clone(), |v, n| {
            plain(&linked(v, n))
        })
        .open(|_, _, kept| {
            let kept: LinkAnswer = decode(kept);
            assert_eq!(kept.state, LinkStateSeen::ConfirmedHere);
        })
        .verb(verbs::LINK_REMOVE, closed, |v, n| plain(&linked(v, n)))
        .hold();
}

/// The two acts of a pact itself are not joined in this build, for the Owner too; no other person is told so.
#[test]
fn a_pact_is_neither_accepted_nor_ended_here() {
    let mut v = Vault::open(proofs_host::Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    let accept = AcceptArgs {
        offer: id("offer", 0),
    };
    let end = EndArgs {
        pact: PactId(id("pact", 0)),
        kind: PactEndKind::Disconnect,
    };
    let answers = [
        v.owner_answer(verbs::ACCEPT, &accept, log_place()),
        v.owner_answer(verbs::END, &end, log_place()),
    ];
    for answer in answers {
        assert_eq!(refused(answer).word, words::PACT_ACT_NOT_JOINED);
    }
}
