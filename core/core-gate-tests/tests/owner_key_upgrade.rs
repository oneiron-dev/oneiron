//! `pack.accept_upgrade`: the version a build links runs once the Owner, or one he opened the verb to, accepts it;
//! what it asks beyond the version before is given by the one who accepts, as far as they may give it.

mod laboratory;
use core_base::register::Name;
use core_checkin::Reply;
use core_decls::grant::{pack_holder, powers};
use core_gate::core_body::part_a::pack::CatalogueAnswer;
use core_gate::words::NOT_AVAILABLE_HERE;
use core_gate::{CallAnswer, CallReq};
use core_grant::Giver;
use core_pack::verbs::ACCEPT_UPGRADE;
use core_pack::words::{DECLARATION_UNREADABLE, UPGRADE_WAITS, VERSION_NOT_NEWER};
use core_pack_api::{ActInput, Version};
use laboratory::*;

const LANTERN: Name = Name::new("lantern");
/// Says the version that runs.
const LIT: Name = Name::new("lantern.lit");

fn lantern(minor: u32, asks: &[Name]) -> Pack {
    let mut d = declared(LANTERN, &[LIT]);
    d.version = Version::new(1, minor, 0);
    d.grant_asked.powers.insert(powers::READ);
    d.grant_asked.powers.extend(asks.iter().cloned());
    pack_of(d, move |_| Ok(says(&minor)))
}

fn accept(lab: &mut Lab, version: &Pack) -> CallReq {
    let frame = ActInput {
        args: version.0.encode(),
        ..ActInput::default()
    };
    lab.request(
        ACCEPT_UPGRADE,
        frame.encode(),
        core_gate::open::vault_place(),
    )
}

fn accepted(answer: CallAnswer) -> (CatalogueAnswer, usize) {
    let (output, receipt) = done(answer);
    (decode(&output), receipt.acts.len())
}

/// Which version runs, if the pack is here at all.
fn lit(lab: &mut Lab, who: &Device) -> Option<u32> {
    match lab.call(who, LIT, &()) {
        CallAnswer::Refused { refusal, .. } if refusal.word == NOT_AVAILABLE_HERE => None,
        answer => Some(decode(&done(answer).0)),
    }
}

fn givers(lab: &Lab) -> Vec<Giver> {
    let standing = lab.gate.folded.grant.standing_of(&pack_holder(&LANTERN));
    standing.into_iter().map(|grant| grant.giver).collect()
}

#[test]
fn owner_key_upgrade() {
    let work = [powers::WORK];
    let mut lab = Lab::with_packs(vec![lantern(1, &[])]);
    let mina = lab.let_in("Mina", &[ACCEPT_UPGRADE, LIT]);
    let mut lab = lab.reopen_with(vec![lantern(2, &[])]);
    assert_eq!(lab.gate.changed_packs().len(), 1);
    assert_eq!(lit(&mut lab, &mina), None);

    // closed: the old version stands, and nobody is asked; what is no declaration is refused as that
    let before = lab.footprint();
    let second = accept(&mut lab, &lantern(2, &[]));
    assert_eq!(refused(lab.tell(&mina, &second)).word, UPGRADE_WAITS);
    let mut unreadable = accept(&mut lab, &lantern(2, &[]));
    unreadable.input = ActInput {
        args: vec![9, 8, 7],
        ..ActInput::default()
    }
    .encode();
    assert_eq!(
        refused(lab.tell(&mina, &unreadable)).word,
        DECLARATION_UNREADABLE
    );
    assert_eq!(lab.footprint(), before);

    // the Owner's yes runs it, once, over a reopen, and the first Grant counts on
    let second = accept(&mut lab, &lantern(2, &[]));
    let (answer, acts) = accepted(lab.tell(OWNER, &second));
    assert_eq!(
        (answer.give_asked, answer.waits.len(), acts),
        (vec![], 0, 1)
    );
    let again = accept(&mut lab, &lantern(2, &[]));
    assert_eq!(refused(lab.tell(OWNER, &again)).word, VERSION_NOT_NEWER);
    let mut lab = lab.reopen();
    assert_eq!((lit(&mut lab, &mina), givers(&lab).len()), (Some(2), 1));

    // hers runs one that asks for more, and says what nobody gave: she may not give it
    let mut lab = lab.reopen_with(vec![lantern(3, &work)]);
    lab.open_to(&mina, &ACCEPT_UPGRADE);
    let third = accept(&mut lab, &lantern(3, &work));
    let (answer, acts) = accepted(lab.tell(&mina, &third));
    assert_eq!((answer.give_asked, acts), (work.to_vec(), 1));
    assert_eq!((lit(&mut lab, &mina), givers(&lab).len()), (Some(3), 1));
}

/// Who may give what the new version asks gives it with their yes; a yes that waited is nothing once the opening is
/// taken back; and an agent's yes that widens a pack waits whatever the modes say.
#[test]
fn an_upgrade_that_asks_for_more_is_given_by_who_accepts_it() {
    let work = [powers::WORK];
    let mut lab = Lab::with_packs(vec![lantern(1, &[])]);
    let mina = lab.let_in("Mina", &[ACCEPT_UPGRADE, LIT, powers::GIVE, powers::WORK]);
    lab.asks_first(mina.person, true);
    let mut lab = lab.reopen_with(vec![lantern(2, &work)]);
    let closed = accept(&mut lab, &lantern(2, &work));
    assert_eq!(refused(lab.tell(&mina, &closed)).word, UPGRADE_WAITS);
    assert!(lab.asks(OWNER).is_empty());

    for stands in [false, true] {
        let opening = lab.open_to(&mina, &ACCEPT_UPGRADE);
        let accepts = accept(&mut lab, &lantern(2, &work));
        let (waits, _) = held(lab.tell(&mina, &accepts));
        if !stands {
            lab.take_back(opening);
        }
        done(lab.answer(OWNER, waits, Reply::ApproveOnce));
        let answer = lab.tell(&mina, &accepts);
        if !stands {
            assert_eq!(refused(answer).word, UPGRADE_WAITS);
            assert_eq!(givers(&lab).len(), 1);
            continue;
        }
        let (answer, acts) = accepted(answer);
        assert_eq!((answer.give_asked, acts), (vec![], 2));
    }
    let mut lab = lab.reopen();
    assert_eq!(lit(&mut lab, &mina), Some(2));
    let [first, more] = givers(&lab).try_into().unwrap();
    let [owner, mina] = [lab.owner, mina.person].map(Giver::Person);
    assert!([[&owner, &mina], [&mina, &owner]].contains(&[&first, &more]));

    let scout = lab.let_in_agent("Scout", &[ACCEPT_UPGRADE, powers::GIVE, powers::ARCHIVE]);
    lab.open_to(&scout, &ACCEPT_UPGRADE);
    let asks = [powers::WORK, powers::ARCHIVE];
    let mut lab = lab.reopen_with(vec![lantern(3, &asks)]);
    let accepts = accept(&mut lab, &lantern(3, &asks));
    held(lab.tell(&scout, &accepts));
}
