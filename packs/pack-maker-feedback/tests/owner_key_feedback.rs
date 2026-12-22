//! Another person's preview is dropped, and a send whose outcome nobody knows is sent again, by the Owner alone until he
//! opens `feedback.bundle.drop` or `feedback.retry`.

#[rustfmt::skip]
#[path = "feedback/harness.rs"]
mod harness;
#[rustfmt::skip]
#[path = "feedback/shelf.rs"]
mod shelf;
#[rustfmt::skip]
#[path = "feedback/tagger.rs"]
mod tagger;

use core_pack_api::ActInput;
use core_pack_api::decls::grant::{owner_open_key, powers};
use harness::{CODE_HOST, Far, ISSUES_PATH, NOTE, home};
use pack_maker_feedback::forms::*;
use pack_maker_feedback::{body, declaration, keys, maker_of_hub, rows_of_a_send, verbs, words};
use proofs_host::openings::{Openings, plain};
use proofs_host::{LetIn, Vault, decode, done, refused};
use std::cell::OnceCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

/// The keeper, whose reports and previews these are, and the hash of the package they are about.
type Kept = Rc<OnceCell<(LetIn, String)>>;

fn preview(v: &mut Vault, kept: &Kept, n: u32) -> Previewed {
    let (keeper, package) = kept.get().unwrap();
    let issue = harness::report(v, Some(keeper.key), package, &format!("{NOTE} #{n}"));
    let args = PreviewArgs {
        issue,
        category: "bug".into(),
    };
    v.done_by(Some(keeper.key), verbs::PREVIEW, &args, home())
}

fn seen(v: &mut Vault, bundle: core_pack_api::base::fingerprint::Id) -> BundleSeen {
    v.owner(verbs::BUNDLE_READ, &BundleRef { bundle }, home())
}

/// A send that the code host answered with "issues are disabled": its outcome is unknown. The frame of its retry.
fn uncertain(v: &mut Vault, kept: &Kept, far: &Mutex<Far>, n: u32) -> ActInput {
    let Previewed { bundle, digest, .. } = preview(v, kept, n);
    let binds = rows_of_a_send(bundle, seen(v, bundle).issue);
    let args = SendArgs {
        bundle,
        digest: digest.clone(),
    };
    let send = ActInput {
        binds: binds.clone(),
        ..harness::Vault::send_frame(&args, bundle)
    };
    far.lock().unwrap().issues_disabled = true;
    done(v.owner_frame(verbs::SEND, send, home()), &verbs::SEND);
    v.ticks(6);
    far.lock().unwrap().issues_disabled = false;
    let args = RetryArgs {
        bundle,
        digest,
        outcome_unknown: true,
    };
    ActInput {
        binds,
        ..harness::Vault::send_frame(&args, bundle)
    }
}

#[test]
fn owner_key_feedback() {
    let kept = Kept::default();
    let far = Arc::new(Mutex::new(Far::default()));
    let (host, held) = (harness::code_host(&far), shelf::Held::default());
    let (shelf, shelf_body) = shelf::shelf(&held);
    let (k0, k1, k2) = (kept.clone(), kept.clone(), kept);
    let filed = far.clone();
    Openings::of(declaration(), body())
        .beside(pack_tasks::declaration(), pack_tasks::body())
        .beside(pack_self_heal::declaration(), pack_self_heal::body())
        .beside(pack_hubs::declaration(), pack_hubs::body())
        .beside(shelf, shelf_body)
        .built(|build| build.reaching(CODE_HOST, &host))
        .prepared(move |v| {
            let (hub, hash) =
                harness::package_from_a_hub(v, &held, "Quillfeather shelf", "# Herons\n");
            harness::bind_maker(v, maker_of_hub(hub));
            let keeper = v.let_in("Keeper", Some(home()));
            k0.set((keeper, hash)).unwrap();
        })
        .ordinary(
            &[
                verbs::BUNDLE_READ,
                verbs::SEND,
                powers::READ,
                powers::WORK,
                pack_self_heal::verbs::ISSUES_LIST,
            ],
            home(),
        )
        .verb(verbs::BUNDLE_DROP, words::NO_SUCH_BUNDLE, move |v, n| {
            let bundle = preview(v, &k1, n).bundle;
            plain(&BundleRef { bundle })
        })
        .open(|v, frame, _| {
            let gone = v.owner_answer(
                verbs::BUNDLE_READ,
                &decode::<BundleRef>(&frame.args),
                home(),
            );
            assert_eq!(refused(gone).word, words::NO_SUCH_BUNDLE);
        })
        .verb(verbs::RETRY, words::RETRY_NOT_PROVED, move |v, n| {
            filed.lock().unwrap().filed.clear();
            uncertain(v, &k2, &filed, n)
        })
        .open(move |v, frame, _| {
            v.ticks(8);
            let asked: RetryArgs = decode(&frame.args);
            assert_eq!(seen(v, asked.bundle).state, DeliveryState::Sent);
            assert_eq!(
                far.lock().unwrap().filed.len(),
                1,
                "one issue at the code host"
            );
        })
        .hold();
}

/// Opened, a retry still sends another person's words over an encrypted connection only.
#[test]
fn an_opened_retry_stays_encrypted() {
    let mut vault = harness::Vault::installed();
    let kept = vault.with_a_preview(None);
    let Previewed { bundle, digest, .. } = kept.previewed;
    vault.far.lock().unwrap().issues_disabled = true;
    done(vault.send(None, bundle, &digest), &verbs::SEND);
    vault.ticks(6);
    for key in [
        keys::SEND_PLAIN_HTTP,
        owner_open_key(verbs::RETRY.as_str()).unwrap(),
    ] {
        vault.set_open(&key, true);
    }
    let bind = MakerBind {
        maker: kept.maker,
        host: CODE_HOST.into(),
        path: ISSUES_PATH.into(),
        login: None,
        encrypted: false,
    };
    let _: MakerMoved = vault.owner(verbs::MAKER_BIND, &bind, home());
    let admin = vault.let_in_an_admin("Ada");
    let answer = vault.retry(Some(admin.key), bundle, &digest, true);
    assert_eq!(
        vault.settled(answer).unwrap_err().0.word,
        words::NOT_ENCRYPTED
    );
}
