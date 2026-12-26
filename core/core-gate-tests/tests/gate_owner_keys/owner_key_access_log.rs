//! `memory.owner_access`, the log of an Owner's reads of what a person holds: the holder sees their own rows' records,
//! the Owner and whom he opens it to see all, and it gives nobody the words. No read of the Owner's is recorded any
//! more, so the records here stood before.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_decls::grant::{owner_open_setting_basis, powers};
use core_gate::core_body::part_a::memory::{OWNER_ACCESS, READ_ROW, SeenRow};
use core_gate::core_body::part_b::vault::RECEIPTS;
use core_memory::owner_access_step;
use core_rows::memory::{OwnerAccess, OwnerAct, TABLE_RECORD};
use core_rows::scope::Moment;
use core_rows::store::{KindDecl, ReaderRule, RowKey, Shape};
use laboratory::*;

const DIARY: Name = Name::new("diary.page");

fn diary() -> Pack {
    let mut d = declared(Name::new("diary"), &[]);
    d.kinds = vec![KindDecl {
        readers: ReaderRule::Holders,
        ..KindDecl::new(DIARY, TABLE_RECORD, Shape::Record)
    }];
    pack_of(d, |_| unreachable!())
}

#[test]
fn owner_key_access_log() {
    let mut lab = Lab::with_packs(vec![probe(), diary()]);
    let home = world("home");
    let [nadia, tomas] =
        ["Nadia", "Tomas"].map(|who| lab.let_in(who, &[powers::READ, powers::WORK]));
    let scout = lab.let_in_agent("Scout", &[powers::READ]);
    let pages = [&nadia, &tomas].map(|who| lab.keep(who, DIARY, "private words", home));
    let given: Option<SeenRow> = decode(&done(lab.call_at(OWNER, READ_ROW, &pages[0], home)).0);
    assert!(given.is_some());
    let all = None::<RowKey>;
    let log: Vec<OwnerAccess> = lab.read(OWNER, OWNER_ACCESS, &all);
    assert_eq!(log, [], "the Owner's read is not recorded");

    let stood = pages.clone().map(|row| {
        let (at, call) = (Moment(lab.clock), id("a read recorded before"));
        let record = OwnerAccess {
            row,
            act: OwnerAct::Read,
            at,
            call,
        };
        lab.plant(owner_access_step(&record, home));
        record
    });
    let own = encode(&[&stood[0]].as_slice());
    let says =
        |lab: &mut Lab, who: &Device, of: &Option<RowKey>| done(lab.call(who, OWNER_ACCESS, of));
    assert_eq!(says(&mut lab, &nadia, &all).0, own);
    assert_eq!(says(&mut lab, &nadia, &Some(pages[1].clone())).0, [0]);
    let for_her = lab.call_for(&scout, nadia.holder(), OWNER_ACCESS, &all);
    assert_eq!(done(for_her).0, own);

    lab.opens_by_its_key(
        (&OWNER_ACCESS, &powers::READ, &RECEIPTS),
        Closed::Says(vec![0]),
        |_| None::<RowKey>,
    );

    // Opened by role switch: the whole log and no words; what was hers anyway uses only her ordinary Grant.
    lab.give_role(scout.holder(), core_decls::grant::roles::MEMBER);
    lab.open_to_all(&OWNER_ACCESS, true);
    let read: Vec<OwnerAccess> = lab.read(&scout, OWNER_ACCESS, &all);
    assert_eq!(read.len(), 2);
    let words: Option<SeenRow> = decode(&done(lab.call_at(&scout, READ_ROW, &pages[0], home)).0);
    assert_eq!(words, None);
    let (hers, receipt) = says(&mut lab, &nadia, &Some(pages[0].clone()));
    assert_eq!((hers, receipt.under.len()), (own, 1));
}
