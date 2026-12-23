//! The bench of the walk's items 3, 4, 8 and 9 after the joins (join B): a second machine that
//! HOLDS the vault, set up through the Gate's own entries only.
//!
//! The walk's first bench paired B with Machine's `answer_pin`, called by B's host outside B's
//! Gate (`item_04_machines::pair_on_owners_yes`, kept for items 6 and GA, which only need B as a
//! caller of A's Gate). Such a B never learns the vault's id nor its own machine id, so it takes
//! nothing in (the finding test in item 4). Here B answers with `Gate::answer_pairing` (J3): B's
//! Gate makes B's key, keeps the pin (Vault's `pin`, VA-12) and names itself by that key. Every
//! other step is `Gate::call` on A by the Owner (proved by the owner's key against
//! `challenge_for`), or `receive::exchange_until_quiet` over `MemoryPort`.

use super::super::bench::*;
use crate::Gate;
use crate::core_body::part_a::memory::PutRecordInput;
use crate::core_body::part_b::machine::{AnswerArgs, MachineArgs, MachineSeen, ResidenceArgs, ShowLinkArgs};
use crate::open::{Start, StoreAt};
use crate::receive::{Exchanged, exchange_until_quiet};
use core_grant::Reach;
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
use core_machine::{MachineClass, MachineId, ResidenceLevel};
use core_people::PersonId;
use core_secret::Keystore;
use core_rows::store::RowKey;
use std::collections::BTreeMap;

/// A machine that joins later, in its own folder: `Gate::open` with `Start::Joining` and an empty
/// keystore (its key is made when it answers a pairing).
pub(crate) struct Joined {
    pub gate: Gate,
    /// Kept so that the folders live as long as the Gate.
    #[allow(dead_code)]
    pub folders: Folders,
}

pub(crate) fn joining_copy(t: crate::Times) -> Joined {
    let folders = Folders::new();
    let ks = Keystore::open(&folders.keys()).expect("the joining machine's keystore");
    let gate = opened(Gate::open(args(StoreAt::Folder(folders.store()), ks, Start::Joining, t)));
    Joined { gate, folders }
}

/// The pairing through the entries: the Owner shows a link on A (`machine.show_link`), B's Gate
/// answers it (`Gate::answer_pairing`), the Owner redeems the answer on A (`machine.redeem`). The
/// machine is answered on the Owner's yes when `answer` is given (the link carries it).
pub(crate) fn pair_through_the_entries(a: &mut Gate, b: &mut Gate, answer: Option<LinkAnswer>, reach: Reach, t: u64) -> MachineId {
    let me = owner(a);
    let link = ShowLinkArgs { reach, answer, temporary: None };
    let offer: ChallengeBoundPin = done_as(call(a, me, &format!("show link {t}"), "machine.show_link", &link, vault_place(), at(t)));
    let reply = b.answer_pairing(&offer, at(t + 1)).unwrap_or_else(|r| panic!("B's Gate answers the pin: {r}"));
    done_as(call(a, me, &format!("redeem {t}"), "machine.redeem", &reply, vault_place(), at(t + 2)))
}

/// The link's answer "yours, the first person's".
pub(crate) fn yours(a: &Gate) -> Option<LinkAnswer> {
    Some(LinkAnswer { owner: first_person(a), class: MachineClass::Yours })
}

pub(crate) fn set_residence(a: &mut Gate, m: MachineId, level: ResidenceLevel, t: u64) -> crate::CallAnswer {
    let me = owner(a);
    call(a, me, &format!("residence {t}"), "machine.set_residence", &ResidenceArgs { machine: m, level }, vault_place(), at(t))
}

pub(crate) fn answer_machine(a: &mut Gate, m: MachineId, owner_person: PersonId, class: MachineClass, t: u64) -> crate::CallAnswer {
    let me = owner(a);
    call(a, me, &format!("answer {t}"), "machine.answer", &AnswerArgs { machine: m, owner: owner_person, class }, vault_place(), at(t))
}

pub(crate) fn pick_home(a: &mut Gate, m: MachineId, t: u64) -> crate::CallAnswer {
    let me = owner(a);
    call(a, me, &format!("home {t}"), "machine.pick_home", &MachineArgs { machine: m }, vault_place(), at(t))
}

pub(crate) fn machines_seen(a: &mut Gate, t: u64) -> Vec<MachineSeen> {
    let me = owner(a);
    done_as(call(a, me, &format!("machines {t}"), "machine.read", &(), vault_place(), at(t)))
}

/// A record the Owner keeps at the home world (a row of content: a shallow copy is sent none).
pub(crate) fn keep_record(a: &mut Gate, text: &str, t: u64) -> RowKey {
    let me = owner(a);
    let input = PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields: BTreeMap::new(),
        source: core_rows::memory::Source::UserStated,
        level: core_rows::scope::level::PRIVATE,
        written_from: Vec::new(),
        origin: format!("walk record {t}").into_bytes(),
        occurred: None,
    };
    done(call(a, me, &format!("record {t}"), "memory.put_record", &input, home(), at(t)));
    core_rows::memory::record_key(core_memory::record_id(&core_memory::shapes::KIND_RECORD, format!("walk record {t}").as_bytes()))
}

/// Rounds of the base host's one driver until both copies rest.
pub(crate) fn in_step(a: &mut Gate, b: &mut Gate, t: u64) -> Exchanged {
    let done = exchange_until_quiet(a, b, at(t), 8);
    let refused: Vec<String> =
        done.reports.iter().flat_map(|(x, y)| x.refused.iter().chain(&y.refused)).map(|r| format!("{}: {}", r.word, r.why)).collect();
    assert!(done.quiet, "the copies come to rest: {refused:?}");
    assert!(refused.is_empty(), "nothing either sends is refused: {refused:?}");
    done
}

/// A of start A, B paired on the Owner's yes with a Grant on the whole vault and set to hold a
/// full copy, and the two in step.
pub(crate) fn two_machines_in_step(f: &Folders) -> (Gate, Joined, MachineId) {
    let mut a = start_a(f);
    let mut b = joining_copy(at(2_900));
    let answer = yours(&a);
    let m = pair_through_the_entries(&mut a, &mut b.gate, answer, Reach::Vault, 3_000);
    done(set_residence(&mut a, m, ResidenceLevel::FullCopy, 3_100));
    in_step(&mut a, &mut b.gate, 3_200);
    (a, b, m)
}

/// The folded state of two machines of one vault, part by part (VA-9).
pub(crate) fn assert_same_fold(x: &Gate, y: &Gate) {
    assert_eq!(x.folded.vault, y.folded.vault, "Vault's part");
    assert_eq!(x.folded.people, y.folded.people, "People's part");
    assert_eq!(x.folded.grant, y.folded.grant, "Grant's part");
    assert_eq!(x.folded.machine, y.folded.machine, "Machine's part");
    assert_eq!(x.folded.setting, y.folded.setting, "Setting's part");
    assert_eq!(x.folded.rooted, y.folded.rooted);
}

// ---------------------------------------------------------------------------------------------
// `walkdue`: a pack with one job wanted once in the vault (item 8)
// ---------------------------------------------------------------------------------------------

pub(crate) mod walkdue {
    use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
    use core_base::register::{Name, Refusal};
    use core_decls::schedule::{JobDecl, When};
    use core_rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};

    pub(crate) const PACK: Name = Name::new("walkdue");
    /// The job, and the verb of the same name its firing calls: runs on the home machine only.
    pub(crate) const ROUND: Name = Name::new("walkdue.round");
    /// One row per firing, keyed by the firing's act.
    pub(crate) const RAN: Name = Name::new("walkdue.ran");
    pub(crate) const PERIOD_MS: u64 = 1_000;
    const COUNT: Name = Name::new("walkdue.count");

    pub(crate) fn declaration() -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(RAN, RAN, Shape::Table)];
        d.effects = vec![EffectDecl { name: COUNT, guarded: false }];
        d.verbs = vec![VerbDecl::write(ROUND, Name::new("walkdue.nothing"), Name::new("walkdue.done"), core_checkin::classes::REVERSIBLE_WORK, Undo::OneWay, &[COUNT])];
        // A job wanted once in the vault: its row on the home machine only, taken over by itself (C12).
        d.jobs = vec![JobDecl::new(ROUND, When::Every { period_ms: PERIOD_MS }).on_the_home_machine().may_be_taken_again()];
        d
    }

    pub(crate) struct Body;

    impl CompiledBody for Body {
        fn pin(&self) -> Pin {
            declaration().pin()
        }
        fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
            if *name != ROUND {
                return Err(Refusal::new(Name::new("walkdue.no_such_verb"), "not a verb of walkdue"));
            }
            let key = RowKey::new(RAN, cx.act.to_stored().to_vec());
            Ok(Answer { output: Vec::new(), batch: Batch::new().expect(key.clone(), Expected::Absent).put(Draft::of(key, RAN, cx.place, &cx.at.0)), waits_on: None, ..Answer::default() })
        }
        fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }
}

fn with_walkdue(a: &mut crate::open::OpenArgs) {
    a.compiled = vec![walkdue::declaration()];
    a.bodies = vec![std::sync::Arc::new(walkdue::Body)];
}

/// A of start A and B joining, both builds carrying `walkdue` (compiled, not installed); B paired on
/// the Owner's yes, a full copy, in step; A picked as the home.
pub(crate) fn two_machines_with_walkdue(f: &Folders) -> (Gate, Joined, MachineId) {
    let mut a = opened(open_with(f, Start::OwnersKey, at(1_000), with_walkdue));
    let folders = Folders::new();
    let ks = Keystore::open(&folders.keys()).expect("the joining machine's keystore");
    let mut join_args = args(StoreAt::Folder(folders.store()), ks, Start::Joining, at(2_900));
    with_walkdue(&mut join_args);
    let mut b = Joined { gate: opened(Gate::open(join_args)), folders };
    let answer = yours(&a);
    let m = pair_through_the_entries(&mut a, &mut b.gate, answer, Reach::Vault, 3_000);
    done(set_residence(&mut a, m, ResidenceLevel::FullCopy, 3_100));
    let here = MachineId(a.machine);
    done(pick_home(&mut a, here, 3_150));
    in_step(&mut a, &mut b.gate, 3_200);
    (a, b, m)
}

/// The Owner installs `walkdue` on A, lifts the candidate's hold (no verb records the core's test
/// run: gate-j2-12), gives the pack its Grant for its job (the install gives none: gate-j2-13) and a
/// policy row so that its reversible work never asks (a pack has no role: gate-j2-14).
pub(crate) fn install_walkdue(a: &mut Gate, t: u64) {
    let me = owner(a);
    done(call_raw(a, me, "install walkdue", "pack.install", walkdue::declaration().encode(), vault_place(), at(t)));
    done(call(a, me, "lift walkdue", "pack.lift_hold", &walkdue::PACK, vault_place(), at(t + 1)));
    let holder = crate::judge::pack_holder(&walkdue::PACK);
    let give = core_grant::fold::Give {
        holder,
        role: None,
        powers: [walkdue::ROUND].into_iter().collect(),
        // A job about nothing is judged at the vault's level, and the vault's level and a place are disjoint.
        reach: Reach::Vault,
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(call(a, me, "give walkdue", "grant.give", &give, vault_place(), at(t + 2)));
    let ann = first_person(a);
    let about = core_checkin::Subject::Class(core_checkin::classes::REVERSIBLE_WORK);
    let whom = core_checkin::Whom::Person(PersonId(holder.id));
    let author = core_checkin::Author::PolicyHolder(ann);
    let row = core_checkin::ModeRow { id: core_checkin::mode_row_id(&about, &Reach::Vault, &whom, &author), about, at: Reach::Vault, whom, mode: core_checkin::Mode::NeverAsk, author };
    done(call(a, me, "walkdue never asks", "checkin.write_mode_row", &crate::core_body::part_b::checkin::ModeChange::Put(row), vault_place(), at(t + 3)));
}

/// How many times this tick fired `job` here: its acts applied, by the actor `actor`.
pub(crate) fn fired(report: &crate::tick::TickReport, job: &core_base::register::Name) -> usize {
    report.receipts.iter().filter(|r| &r.verb == job && r.end == crate::types::ReceiptEnd::Applied && !r.under.is_empty()).count()
}
