//! What another person imported is theirs and the Owner's: `import.run`, `import.source.detach`, `import.upload.discard`,
//! `import.batch.undo` and the plan of a run open to anyone else by a key of their own each.

#[allow(dead_code)]
#[rustfmt::skip]
#[path = "real_vault/fixtures.rs"]
mod fixtures;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::powers;
use fixtures::{home, zip_of};
use pack_source_import::forms::*;
use pack_source_import::{body, declaration, verbs, words};
use proofs_host::openings::{Openings, plain};
use proofs_host::{LetIn, Vault, decode, refused};
use std::cell::OnceCell;
use std::rc::Rc;

/// The two people whose sources and uploads these are.
type Keepers = Rc<OnceCell<[LetIn; 2]>>;

fn source(v: &mut Vault, keepers: &Keepers) -> Id {
    let attach = Attach {
        adapter: Adapter::Shipped(Format::TextFolder),
        standing: true,
    };
    let keeper = keepers.get().unwrap()[0].key;
    let attached: SourceStated = v.done_by(Some(keeper), verbs::SOURCE_ATTACH, &attach, home());
    attached.source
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

/// A run of one keeper's source over an upload of the other's.
fn run(v: &mut Vault, keepers: &Keepers, n: u32) -> Run {
    Run {
        source: source(v, keepers),
        upload: Some(upload(v, keepers.get().unwrap()[1], n)),
        file_stem: None,
        lose_unlanded: false,
    }
}

fn both() -> Counts {
    Counts {
        seen: 2,
        landed: 2,
        ..Counts::default()
    }
}

#[test]
fn owner_key_import() {
    let keepers = Keepers::default();
    let k = || keepers.clone();
    let (k0, k1, k2, k3, k4, k5) = (k(), k(), k(), k(), k(), k());
    let own = [
        verbs::SOURCE_ATTACH,
        verbs::UPLOAD_PUT,
        verbs::READ,
        powers::READ,
    ];
    Openings::of(declaration(), body())
        .ordinary(&own, home())
        .prepared(move |v| {
            let keepers = ["Ada", "Noor"].map(|name| v.let_in(name, None));
            for keeper in keepers {
                let holder = core_grant::Holder::person(keeper.person);
                let own: Vec<_> = own.iter().cloned().chain([verbs::RUN]).collect();
                v.give(holder, None, &own, core_grant::Reach::Vault);
            }
            k0.set(keepers).unwrap();
        })
        .verb(verbs::RUN, words::NOT_THE_IMPORTERS, move |v, n| {
            plain(&run(v, &k1, n))
        })
        .open(|_, _, output| assert_eq!(decode::<Ran>(output).counts, both()))
        .verb(
            verbs::UPLOAD_DISCARD,
            words::NOT_THE_IMPORTERS,
            move |v, n| {
                let upload = upload(v, k2.get().unwrap()[1], n);
                plain(&UploadNamed { upload })
            },
        )
        .open(|v, frame, _| {
            let again = v.owner_frame(verbs::UPLOAD_DISCARD, frame.clone(), home());
            assert_eq!(refused(again).word, words::NO_SUCH_UPLOAD);
        })
        .verb(
            verbs::SOURCE_DETACH,
            words::NOT_THE_IMPORTERS,
            move |v, _| {
                let source = source(v, &k3);
                plain(&SourceNamed { source })
            },
        )
        .open(|v, frame, _| {
            let SourceNamed { source } = decode(&frame.args);
            let run = Run {
                source,
                upload: None,
                file_stem: None,
                lose_unlanded: false,
            };
            for verb in [verbs::RUN, verbs::PLAN] {
                let detached = v.owner_answer(verb, &run, home());
                assert_eq!(refused(detached).word, words::SOURCE_DETACHED);
            }
        })
        .verb(verbs::BATCH_UNDO, words::NOT_THE_IMPORTERS, move |v, n| {
            let keeper = k4.get().unwrap()[0];
            let run = Run {
                source: source(v, &k4),
                upload: Some(upload(v, keeper, n)),
                file_stem: None,
                lose_unlanded: false,
            };
            let ran: Ran = v.done_by(Some(keeper.key), verbs::RUN, &run, home());
            plain(&BatchNamed { batch: ran.batch })
        })
        .open(|_, _, output| assert_eq!(decode::<Undone>(output).archived, 2))
        // closed, a plan says no more than one over an upload that is not there
        .reads(
            verbs::PLAN,
            move |v, n| plain(&run(v, &k5, n)),
            |v, frame, output| {
                let absent = Run {
                    upload: Some(Id::of(fixtures::TEST, &[b"no upload"])),
                    ..decode(&frame.args)
                };
                let absent: Planned = v.owner(verbs::PLAN, &absent, home());
                assert_eq!(decode::<Planned>(output), absent);
                assert_eq!((absent.counts, absent.complete), (Counts::default(), false));
            },
        )
        .open(|_, _, output| {
            let planned: Planned = decode(output);
            assert_eq!((planned.counts, planned.complete), (both(), true));
        })
        .hold();
}
