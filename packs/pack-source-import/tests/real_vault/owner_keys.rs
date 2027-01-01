use crate::fixtures::{home, request, zip_of};
use core_pack_api::{
    ActInput,
    base::fingerprint::Id,
    decls::grant::{Holder, Reach, powers},
};
use pack_source_import::forms::*;
use pack_source_import::{body, declaration, verbs, words::NOT_THE_IMPORTERS};
use proofs_host::openings::{Openings, plain};
use proofs_host::{LetIn, Vault, decode, refused};
use std::{cell::OnceCell, rc::Rc};

fn source(v: &mut Vault, by: LetIn) -> Id {
    let args = Attach {
        adapter: Adapter::Shipped(Format::TextFolder),
        standing: true,
    };
    let source: SourceStated = v.done_by(Some(by.key), verbs::SOURCE_ATTACH, &args, home());
    source.source
}

fn upload(v: &mut Vault, by: LetIn, n: u32) -> Id {
    let (a, b) = (format!("First page {n}."), format!("Second page {n}."));
    let bytes = zip_of(&[("a.txt", a.as_bytes()), ("b.txt", b.as_bytes())], &[]);
    let put: Uploaded = v.done_by(
        Some(by.key),
        verbs::UPLOAD_PUT,
        &UploadPut { bytes },
        home(),
    );
    put.upload
}

#[test]
fn owner_key_import() {
    let keepers = Rc::new(OnceCell::new());
    let setup = keepers.clone();
    let using = |f: fn(&mut Vault, u32, [LetIn; 2]) -> ActInput| {
        let keepers = keepers.clone();
        move |v: &mut Vault, n| f(v, n, *keepers.get().unwrap())
    };
    let mixed = using(|v, n, [a, b]| plain(&request(source(v, a), Some(upload(v, b, n)), None)));
    let mut own = vec![
        verbs::SOURCE_ATTACH,
        verbs::UPLOAD_PUT,
        verbs::READ,
        powers::READ,
    ];
    let openings = Openings::of(declaration(), body()).ordinary(&own, home());
    own.push(verbs::RUN);
    let both = Counts {
        seen: 2,
        landed: 2,
        ..Counts::default()
    };
    openings
        .prepared(move |v| {
            let pair = ["Ada", "Noor"].map(|name| v.let_in(name, None));
            for p in pair {
                v.give(Holder::person(p.person), None, &own, Reach::Vault);
            }
            setup.set(pair).unwrap();
        })
        .verb(verbs::RUN, NOT_THE_IMPORTERS, mixed.clone())
        .open(move |_, _, out| assert_eq!(decode::<Ran>(out).counts, both))
        .verb(
            verbs::UPLOAD_DISCARD,
            NOT_THE_IMPORTERS,
            using(|v, n, [_, by]| {
                plain(&UploadNamed {
                    upload: upload(v, by, n),
                })
            }),
        )
        .open(|v, frame, _| {
            let again = v.owner_frame(verbs::UPLOAD_DISCARD, frame.clone(), home());
            assert_eq!(
                refused(again).word,
                pack_source_import::words::NO_SUCH_UPLOAD
            );
        })
        .verb(
            verbs::SOURCE_DETACH,
            NOT_THE_IMPORTERS,
            using(|v, _, [by, _]| {
                plain(&SourceNamed {
                    source: source(v, by),
                })
            }),
        )
        .open(|v, frame, _| {
            let SourceNamed { source } = decode(&frame.args);
            for verb in [verbs::RUN, verbs::PLAN] {
                let again = v.owner_answer(verb, &request(source, None, None), home());
                assert_eq!(
                    refused(again).word,
                    pack_source_import::words::SOURCE_DETACHED
                );
            }
        })
        .verb(
            verbs::BATCH_UNDO,
            NOT_THE_IMPORTERS,
            using(|v, n, [by, _]| {
                let args = request(source(v, by), Some(upload(v, by, n)), None);
                let ran: Ran = v.done_by(Some(by.key), verbs::RUN, &args, home());
                plain(&BatchNamed { batch: ran.batch })
            }),
        )
        .open(|_, _, out| assert_eq!(decode::<Undone>(out).archived, 2))
        .reads(verbs::PLAN, mixed, |v, frame, out| {
            let mut ask: Run = decode(&frame.args);
            ask.upload = Some(proofs_host::models::id("absent"));
            let absent: Planned = v.owner(verbs::PLAN, &ask, home());
            assert_eq!(decode::<Planned>(out), absent);
            assert_eq!((absent.counts, absent.complete), (Counts::default(), false));
        })
        .open(move |_, _, out| {
            let plan: Planned = decode(out);
            assert_eq!((plan.counts, plan.complete), (both, true));
        })
        .hold();
}
