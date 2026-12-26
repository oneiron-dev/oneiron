//! A caller program acts as its caller, by the Gate's ordinary judgement: no Grant goes to the pack that runs it.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_gate::CallAnswer;
use core_grant::words::MISSING_POWER;
use core_pack_api::{Declaration, Version};
use laboratory::*;

const PAGE: Name = Name::new("page");
const READ: Name = Name::new("page.read");
const WRITE: Name = Name::new("page.write");
const ITEM: Name = Name::new("page.item");

fn page() -> Pack {
    let mut d = declared(PAGE, &[READ]);
    d.kinds = vec![table(&ITEM)];
    d.verbs.push(writes(&PAGE, &WRITE));
    pack_of(d, |run| match *run.verb == READ {
        true => Ok(says(&run.view.get(&item(&ITEM)).is_some())),
        false => Ok(run.put(&ITEM, &())),
    })
}

fn replies(answer: CallAnswer) -> Replies {
    decode(&done(answer).0)
}

#[test]
fn ordinary_call_still_meets_the_empty_grant() {
    let mut lab = Lab::with_packs(vec![script(), page()]);
    let (yes, no) = (Ok(Some(encode(&true))), Ok(Some(encode(&false))));
    let [read, write] = [READ, WRITE].map(|verb| lab.step(&verb, &()));
    let alone = vec![read.clone()];
    assert_eq!(replies(lab.call(OWNER, RUN, &alone)), [no]);
    let ordinary = replies(lab.call(OWNER, ORDINARY, &alone));
    assert_eq!(ordinary, [Err(MISSING_POWER)]);

    let mina = lab.let_in("Mina", &[RUN, WRITE]);
    let may_read = lab.give(mina.holder(), &[READ]);
    let both = vec![write, read];
    let expected = [Ok(Some(vec![])), yes];
    assert_eq!(replies(lab.call(&mina, RUN, &both)), expected);
    // The next program meets the Grants as they stand then.
    lab.take_back(may_read);
    assert_eq!(replies(lab.call(&mina, RUN, &both))[1], Err(MISSING_POWER));
    // A step that asks first makes the whole program wait.
    lab.asks_first(mina.person, true);
    held(lab.call(&mina, RUN, &both));
}

#[test]
fn the_mark_is_local_sorted_and_absent_from_old_bytes() {
    let mut d = Declaration::new(Name::new("sample"), Version::new(1, 0, 0));
    let bytes = d.encode();
    let pin = "3d9dfd638657bc23d1db345b2d0eb4e977c42209b0d94d47b82e004497a6eb6e";
    assert_eq!(core_base::hex::encode(&d.pin().hash.0), pin);
    let own = Name::new("sample.run");
    d.runs_caller_program = vec![own.clone(), READ];
    assert!(d.runs_caller_program(&own) && !d.runs_caller_program(&READ));
    let marked = d.encode();
    assert_ne!(marked, bytes);
    d.runs_caller_program.reverse();
    assert_eq!(d.encode(), marked);
    assert_eq!(Declaration::decode(&marked).unwrap(), d.canonical());
}
