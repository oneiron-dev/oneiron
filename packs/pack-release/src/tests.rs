//! The installed pack in a rooted vault: its declaration, what a decision stands on, and an erase without its body.
//! Asking, answering and a restart through the real program are Home's test (`hosts/home/tests/company_release.rs`).

use crate::admission::Pair;
use crate::filing::{Filing, Manifest, Part, ResultKind, Verdict};
use crate::inspection::{Inspection, Lookup};
use crate::requirements::{REQUIRED, place_key};
use crate::rows::{HEAD, Head, head_key};
use crate::{PACK, body, declaration, verbs, words};
use core_gate::core_body::part_a::pack::{CatalogueListing, LIST_CATALOGUE, Nothing};
use core_gate::core_body::part_b::grant::{SHOW, Shown};
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::base::register::Name;
use core_pack_api::base::{Id, Purpose, hex};
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::WrittenApart;
use core_pack_api::{ActInput, CompiledBody, Declaration, FormNames, Pin, Version};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.release.installed"), &[label.as_bytes()])
}

/// The place of the vault's own acts (`core_vault::log::log_place`), where the Owner switches a pack off.
fn vault_place() -> Place {
    Place::whole_world(Id::of(Purpose::new("vault.log_place"), &[]))
}

struct House {
    vault: Vault,
    place: Place,
    checker: LetIn,
    publisher: LetIn,
    /// The one Grant the publisher holds.
    grant: Id,
}

impl House {
    fn new() -> House {
        House::of(Build::default().with_pack(declaration(), body()))
    }

    /// The pack of `build` installed and one part required at one place, a checker who may only file there, and a
    /// publisher. Nobody is asked: these tests are about what stands behind a decision once it may go.
    fn of(build: Build) -> House {
        let release = build.compiled[0].clone();
        let mut vault = Vault::open(build);
        vault.install(&release);
        vault.never_ask_for_reversible_work();
        let place = Place::whole_world(id("world"));
        let required = Value::List(vec![Value::Text("scan".into())]);
        let policy = Value::Map([(place_key(place), required)].into());
        let set = vault.set(None, REQUIRED, policy);
        vault.done_or_confirmed(set, &Name::new("setting.set"));

        let checker = vault.let_in("checker", None);
        let publisher = vault.let_in("publisher", None);
        let holder = Holder::person(publisher.person.0);
        let decides = [verbs::PUBLISH, verbs::READ, powers::READ];
        vault.give(holder, None, &decides, Reach::At(place));
        let files = Holder::person(checker.person.0);
        vault.give(files, None, &[verbs::FILE], Reach::At(place));
        let shown: Shown = vault.owner(SHOW, &(), place);
        let held = shown.grants.iter().filter(|(g, _)| g.holder == holder);
        let held: Vec<Id> = held.map(|(g, _)| g.id.0).collect();
        let [grant] = held[..] else {
            panic!("the publisher holds one Grant: {held:?}")
        };
        House {
            vault,
            place,
            checker,
            publisher,
            grant,
        }
    }

    /// The checker files a clean, complete filing that names the Grants `under`.
    fn file(&mut self, request: &str, under: Vec<Id>) -> (Filing, Pair) {
        let digest = |what: &str| hex::encode(&file_hash(format!("{request} {what}").as_bytes()));
        let manifest = Manifest {
            request: id(request),
            asker: id("asker"),
            source: digest("source"),
            publisher: self.publisher.person.0,
            under,
            target: digest("target"),
            audience: digest("audience"),
            payload: digest("payload"),
            parts: vec![Part {
                name: "scan".into(),
                digest: digest("scan"),
            }],
        };
        let verdict = Verdict {
            manifest: manifest.digest_at(self.place).expect("a manifest"),
            result: ResultKind::Clean,
        };
        let filing = Filing { manifest, verdict };
        let by = Some(self.checker.key);
        let pair = self.vault.done_by(by, verbs::FILE, &filing, self.place);
        (filing, pair)
    }

    fn publish(&mut self, args: Vec<u8>) -> CallAnswer {
        let frame = ActInput {
            args,
            ..ActInput::default()
        };
        let by = Some(self.publisher.key);
        self.vault.call(by, verbs::PUBLISH, frame, self.place)
    }

    fn ready_by(&mut self, request: Id) -> Option<Id> {
        let by = Some(self.publisher.key);
        let lookup = Lookup { request };
        let seen: Inspection = self.vault.done_by(by, verbs::READ, &lookup, self.place);
        seen.ready_by
    }

    /// The pack's declaration in force here, and what this vault does with two versions of a head written apart.
    fn in_force(&mut self) -> (Option<Pin>, Option<WrittenApart>) {
        let listing: CatalogueListing = self.vault.owner(LIST_CATALOGUE, &Nothing, vault_place());
        let release = listing.packs.into_iter().find(|pack| pack.name == PACK);
        let head = self.vault.host().gate().tables.kinds.get(&HEAD);
        (
            release.and_then(|pack| pack.pin_in_force),
            head.map(|kind| kind.written_apart),
        )
    }
}

fn bytes(form: &impl serde::Serialize) -> Vec<u8> {
    postcard::to_allocvec(form).expect("plain data")
}

#[test]
fn the_declaration_walks_its_four_forms_and_reaches_nothing_outside() {
    let d = declaration();
    let mut walked = FormNames::default();
    crate::forms(&mut walked);
    assert_eq!(walked.against(&d), Ok(4));
    assert_eq!(body().pin(), d.pin());
    assert_eq!(Declaration::decode(&d.encode()), Ok(d.canonical()));
    // It asks no Grant, opens itself to no role, runs nothing by itself and names no way out of the vault.
    assert!(d.grant_asked.powers.is_empty() && d.words.role_presets.is_empty());
    assert!(d.jobs.is_empty() && d.work.is_empty() && d.hooks.is_empty() && d.hears.is_empty());
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty());
    assert!(d.verbs.iter().all(|verb| verb.ports.is_empty()));
    assert!(d.effects.iter().all(|effect| !effect.guarded));
}

/// The manifest pins the Grants of the decision it was checked for. Another chain, a longer one or an empty one is
/// not that decision, though the publisher's power would let the act go: only the Gate can tell, and it does.
#[test]
fn a_decision_stands_on_exactly_the_filed_grants() {
    let mut house = House::new();
    let (grant, other) = (house.grant, id("another grant"));
    let wrong = [
        ("no grant named", vec![]),
        ("another grant named", vec![other]),
        ("one grant too many", vec![grant, other]),
    ];
    for (request, under) in wrong {
        let (_, pair) = house.file(request, under);
        let refusal = refused(house.publish(bytes(&pair)));
        assert_eq!(refusal.word.as_str(), "gate.power_ended", "{request}");
        assert_eq!(house.ready_by(pair.request), None, "{request}");
    }

    let (_, pair) = house.file("the exact grant", vec![grant]);
    let (output, receipt) = done(house.publish(bytes(&pair)), &verbs::PUBLISH);
    assert_eq!(decode::<Pair>(&output), pair);
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    assert_eq!(receipt.under, [grant]);
    assert_eq!(receipt.word, Some(words::READY));
    let publisher = house.publisher.person.0;
    assert_eq!(house.ready_by(pair.request), Some(publisher));
}

/// There is no "whatever is current": a request alone is no decision, and nothing after the form goes unread.
#[test]
fn a_request_alone_or_a_form_with_more_after_it_decides_nothing() {
    let mut house = House::new();
    let (_, pair) = house.file("the whole form", vec![house.grant]);
    let request = pair.request;
    let alone = bytes(&Lookup { request });
    let more = [bytes(&pair), vec![0]].concat();
    for args in [alone, more] {
        assert_eq!(refused(house.publish(args)).word, words::INVALID);
    }
    assert_eq!(house.ready_by(request), None);
    done(house.publish(bytes(&pair)), &verbs::PUBLISH);
}

/// The erase is the core's, by the kinds the pack declared: it needs no code of the pack. What stays is the fence,
/// which holds two ids and no word of the filing, so an erased request cannot be decided a second time.
#[test]
fn an_erase_reaches_a_ready_filing_with_the_body_switched_off() {
    let mut house = House::new();
    let (filing, pair) = house.file("to be erased", vec![house.grant]);
    done(house.publish(bytes(&pair)), &verbs::PUBLISH);
    let manifest = &filing.manifest;
    let digests = [
        &manifest.source,
        &manifest.target,
        &manifest.audience,
        &manifest.payload,
        &manifest.parts[0].digest,
        &filing.verdict.manifest,
    ];
    for digest in digests {
        let holding = house.vault.tables_holding(digest.as_bytes());
        assert_eq!(holding, ["release.detail (release.detail)"]);
    }

    house.vault.reopen();
    let off = Name::new("pack.switch_off");
    let switched = house.vault.owner_answer(off.clone(), &PACK, vault_place());
    done(switched, &off);
    let request = pair.request;
    let read = house
        .vault
        .owner_answer(verbs::READ, &Lookup { request }, house.place);
    let halted = refused(read);
    assert_ne!(halted.word, words::MISSING, "the body still answers");

    let record = record_key(RecordId(pair.revision));
    house.vault.erase(&record, house.place);
    for digest in digests {
        let holding = house.vault.tables_holding(digest.as_bytes());
        assert!(holding.is_empty(), "kept after the erase: {holding:?}");
    }
    let rows = house.vault.stored_rows();
    assert!(rows.iter().all(|(key, _)| *key != record));
    let fence = head_key(house.place, request);
    let (_, row) = rows.iter().find(|(key, _)| *key == fence).unwrap();
    let publisher = house.publisher.person.0;
    let kept = Head {
        revision: pair.revision,
        ready_by: Some(publisher),
    };
    assert_eq!(row.read_in_form::<Head>().unwrap(), kept);
}

/// Two declarations went out as 0.1.0: before and since two versions of a head both stand. A vault keeps the first
/// hash it saw under a version, so one from before can take the change under a newer version alone. The shipped one is
/// in force after the next open, with no act of the Owner, and what was filed before is decided under it.
#[test]
fn a_vault_from_before_moves_to_the_shipped_version_at_its_next_open() {
    let now = Build::default().with_pack(declaration(), body());
    let before = now.linked_before(|release| {
        release.version = Version::new(0, 1, 0);
        let mut kinds = release.kinds.iter_mut();
        let head = kinds.find(|kind| kind.name == HEAD).expect("its head");
        head.written_apart = WrittenApart::LaterStands;
    });
    let first = before.compiled[0].pin();
    let mut house = House::of(before);
    let (_, pair) = house.file("filed before", vec![house.grant]);
    let later = Some(WrittenApart::LaterStands);
    assert_eq!(house.in_force(), (Some(first), later));

    house.vault.build = now;
    house.vault.reopen();
    let both = Some(WrittenApart::BothStand);
    assert_eq!(house.in_force(), (Some(declaration().pin()), both));
    done(house.publish(bytes(&pair)), &verbs::PUBLISH);
    let publisher = house.publisher.person.0;
    assert_eq!(house.ready_by(pair.request), Some(publisher));
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION.
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 39df51b251e07df8543b6e6df1cea9d73ca42a8f7178dca6985b7c6eb5037210",
    );
}

#[rustfmt::skip]
#[path = "../../declaration_pin.rs"]
mod declaration_pin;
