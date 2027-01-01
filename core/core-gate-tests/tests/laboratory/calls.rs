//! Calls beside the usual ones: for another person, at a narrower place, on a second machine, paid from a line; and the
//! accept of a link.

use super::{Device, Lab, OWNER, at, done, done_as, encode, frame_on, granted, id};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_checkin::{ProofKind, Reply};
use core_decls::grant::{GrantId, GrantKind, Holder, Reach};
use core_decls::setting::Value;
use core_gate::HeldId;
use core_gate::call::invitee::accept_on_own_proof;
use core_gate::call::read_held;
use core_gate::commit::commit_at;
use core_gate::core_body::part_a::memory::{
    PUT_EDGE, PUT_ENTITY, PUT_RECORD, PutEdgeInput, PutEntityInput, PutRecordInput, SearchQuery,
};
use core_gate::core_body::part_b::checkin::{ANSWER, AnswerArgs};
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::line::OPEN;
use core_gate::core_body::part_b::people::Invited;
use core_gate::meter::{Admission, Mode, Quote, Restriction};
use core_gate::open::{plan_of, vault_place};
use core_gate::receive::exchange_until_quiet;
use core_gate::tables::COMPACTION_THRESHOLD_DEFAULT_BYTES;
use core_gate::tables::keys::COMPACTION_THRESHOLD_BYTES;
use core_gate::{CallAnswer, CallId, CallReq, Gate, Origin, ReceiptEnd};
use core_grant::fold::Give;
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, LineSpec, Unit, UnitClass};
use core_rows::memory::{EntityId, Source};
use core_rows::scope::{Place, level};
use core_rows::store::{Batch, RowKey};
use serde::Serialize;

/// A call the Owner pays for, and what this machine reserved for it.
pub struct Reserved {
    req: CallReq,
    pub quote: Quote,
    lease: Admission,
}

pub(crate) fn role_extension(
    gate: &Gate,
    role: Name,
    powers: &[Name],
) -> core_decls::setting::SlotValue {
    use core_decls::setting::{SlotValue, Value};
    use core_setting::{ReadAt, SettingPlace};
    let in_force = core_setting::value_in_force(
        &gate.store.snapshot(),
        &gate.tables.keys,
        &core_grant::KEY_ROLE_TABLE,
        &ReadAt::vault(),
    )
    .expect("role table reads")
    .value;
    let Value::Map(mut roles) = in_force else {
        panic!("role table is a map");
    };
    let Some(Value::List(list)) = roles.get_mut(role.as_str()) else {
        panic!("role {role} missing from role table");
    };
    for power in powers.iter().cloned().map(Value::Name) {
        if !list.contains(&power) {
            list.push(power);
        }
    }
    SlotValue {
        key: core_grant::KEY_ROLE_TABLE,
        place: SettingPlace::Vault,
        value: Value::Map(roles),
    }
}

impl Lab {
    /// A call `who` makes for another holder.
    pub fn call_for<'a, T: Serialize>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        for_whom: Holder,
        verb: Name,
        args: &T,
    ) -> CallAnswer {
        let mut req = self.request_at(verb, args, vault_place());
        req.for_whom = Some(for_whom);
        self.tell(who, &req)
    }

    pub fn open_line(&mut self, unit: Unit) -> LineId {
        self.open_line_at(self.owner.0, unit, vault_place())
    }

    pub fn open_line_at(&mut self, payer: Id, unit: Unit, place: Place) -> LineId {
        let spec = LineSpec {
            payer,
            unit,
            place,
            issuer: Some(self.machine()),
        };
        self.read(OWNER, OPEN, &spec)
    }

    pub fn reserved(&mut self, verb: Name, amount: u64) -> Reserved {
        self.reserved_under(verb, amount, Name::new("laboratory.cents"), Vec::new())
    }

    pub fn reserved_under(
        &mut self,
        verb: Name,
        amount: u64,
        cents: Name,
        restrictions: Vec<Restriction>,
    ) -> Reserved {
        let unit = Unit::new(UnitClass::Cash, cents);
        let line = self.open_line(unit.clone());
        let mut req = self.request_at(verb, &(), vault_place());
        let hold = HoldRequest {
            line,
            amount,
            unit,
            held_for: HeldFor::Act(req.call.0),
        };
        let quote = Quote {
            request: IssuerRequest {
                issuer: self.machine(),
                generation: 1,
                hold,
            },
            effect: id("the effect paid for"),
            client: self.machine(),
            person: self.owner.0,
            provider: "recording".into(),
            account: "shared".into(),
            parents: Vec::new(),
            mode: Mode::Measured,
            quantum_ms: 1_000,
            units: 1,
            restrictions,
        };
        let t = self.next();
        req.presented = self.proof(OWNER, req.call, t);
        let lease = self.gate.reserve_metered(&req, &quote, t).unwrap();
        Reserved { req, quote, lease }
    }

    /// One telling of a reserved call, on what was reserved for it.
    pub fn tell_reserved(&mut self, of: &Reserved) -> CallAnswer {
        let t = self.next();
        let mut req = of.req.clone();
        req.presented = self.proof(OWNER, req.call, t);
        self.gate.call_metered(req, &of.quote, &of.lease, t)
    }

    /// The Owner's Grant of these powers at `place` alone.
    pub fn give_at(&mut self, holder: Holder, powers: &[Name], place: Place) -> GrantId {
        let powers = powers.iter().cloned().collect();
        let give = Give::new(holder, None, powers, Reach::At(place), GrantKind::Ordinary);
        let receipt = self.owner(GIVE, &give);
        granted(&receipt)
    }

    /// The Owner's Grant of `role` at `place` alone.
    pub fn give_role_at(&mut self, holder: Holder, role: Name, place: Place) -> GrantId {
        let give = Give::new(
            holder,
            Some(role),
            Default::default(),
            Reach::At(place),
            GrantKind::Ordinary,
        );
        let receipt = self.owner(GIVE, &give);
        granted(&receipt)
    }

    /// The Owner adds `powers` to `role` in `grant.role_scope` at the vault slot.
    pub fn add_role_powers(&mut self, role: Name, powers: &[Name]) {
        use core_gate::core_body::part_a::setting;
        let args = role_extension(&self.gate, role, powers);
        done(self.call(OWNER, setting::SET, &args));
    }

    /// The accept of an invitation by link, with a new device's own proof.
    pub fn join(&mut self, label: &str, invited: &Invited, secret: [u8; 32]) -> Device {
        let device = Device::new(invited.person);
        let t = self.next();
        let call = format!("join-{label}-{}", t.recording.0);
        let joined = accept_on_own_proof(
            &mut self.gate,
            &device.keys,
            &device.key,
            invited.invitation,
            secret,
            &call,
            vault_place(),
            t,
        );
        done(joined.unwrap());
        device
    }

    /// A record of `kind` with this text, kept at `place` by `who`: its key.
    pub fn keep<'a>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        kind: Name,
        text: &str,
        place: Place,
    ) -> RowKey {
        let record = record_input(kind, text, self.clock);
        self.read_at(who, PUT_RECORD, &record, place)
    }

    /// An entity of `kind` with this name, open to whoever reads `place`, kept there by `who`: its key.
    pub fn keep_entity<'a>(
        &mut self,
        who: impl Into<Option<&'a Device>>,
        kind: Name,
        label: &str,
        place: Place,
    ) -> RowKey {
        let entity = entity_input(kind, self.clock.to_le_bytes(), label, level::PUBLIC);
        self.read_at(who, PUT_ENTITY, &entity, place)
    }

    /// An edge of Memory's own from one entity to another, put at `place` by the Owner: its key.
    pub fn link(&mut self, from: &RowKey, to: &RowKey, place: Place) -> RowKey {
        let edge = PutEdgeInput {
            from: entity_of(from),
            to: entity_of(to),
            relation: Name::new("laboratory.linked_to"),
            weight: None,
            level: level::PUBLIC,
            written_from: Vec::new(),
        };
        self.read_at(OWNER, PUT_EDGE, &edge, place)
    }

    /// The Owner's yes by hand to the ask of a held act, where the ask wants no key.
    pub fn confirm_by_hand(&mut self, held: HeldId) -> CallAnswer {
        let act = read_held(&self.rows(), &held).unwrap().0;
        let args = AnswerArgs {
            ask: act.ask,
            reply: Reply::ApproveOnce,
            proof: ProofKind::ConfirmByHand,
            effect: act.effect,
        };
        self.call_at(super::OWNER, ANSWER, &args, act.place)
    }

    /// Rows as a commit of the host's own puts them, past every verb: a damaged or an older vault.
    pub fn plant(&mut self, batch: Batch) {
        let t = self.next();
        let call = CallId::of(&[b"planted", &t.recording.0.to_le_bytes()]);
        let (owner, end) = (Holder::person(self.owner), ReceiptEnd::Applied);
        let plan = plan_of(call, PUT_RECORD, owner, Origin::Host, end, batch);
        commit_at(&mut self.gate, plan, t).unwrap();
    }

    /// The vault's folder: its store's files.
    pub fn store_folder(&self) -> std::path::PathBuf {
        self.dir.path().join("vault")
    }

    /// The files of pages of the store, by their names in its folder (none before the first compaction): a
    /// compaction writes what changed as one new file under a name no file had, so the names are others after it.
    pub fn pages(&self) -> Option<String> {
        let files = std::fs::read_dir(self.store_folder()).unwrap();
        let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
        let mut pages: Vec<_> = names.filter(|n| n.starts_with("oneiron.pages.")).collect();
        assert!(
            !pages.iter().any(|n| n.ends_with(".tmp")),
            "none half written: {pages:?}"
        );
        pages.sort();
        (!pages.is_empty()).then(|| pages.join(" "))
    }

    /// Every file of the store's folder, opened with the folder's file key and unpacked.
    pub fn unpacked(&mut self) -> core_store::Unpacked {
        self.gate.finish_compaction().unwrap();
        let folder = self.store_folder();
        let (_, key) = self.gate.keystore.file_key_for_folder(&folder).unwrap();
        core_store::unpack(&core_store::FolderFiles::new(&folder), &key).unwrap()
    }

    #[track_caller]
    pub fn assert_on_disk(&mut self, words: &[&str], present: bool) -> core_store::Unpacked {
        let files = self.unpacked();
        assert_eq!(files.unopened, 0);
        assert!(
            files.unlisted.is_empty(),
            "unlisted files: {:?}",
            files.unlisted
        );
        for word in words {
            assert_eq!(files.holds(word.as_bytes()), present, "on disk: {word:?}");
        }
        files
    }

    /// The files of rows that the journal's head names, by name.
    pub fn files_of_rows(&mut self) -> Vec<String> {
        let listed = self.unpacked().listed.into_iter();
        let of_rows = listed.filter(|file| !file.made_from_rows && !file.of_words);
        of_rows.map(|file| file.name).collect()
    }

    /// A tick writes what was changed as a file of its own, as it does once the journal is long: the files of rows
    /// after it.
    pub fn writes_a_file(&mut self) -> Vec<String> {
        self.set(COMPACTION_THRESHOLD_BYTES, Value::Int(1));
        self.tick();
        let files = self.files_of_rows();
        let as_it_starts = Value::Int(COMPACTION_THRESHOLD_DEFAULT_BYTES);
        self.set(COMPACTION_THRESHOLD_BYTES, as_it_starts);
        files
    }

    /// This vault and a paired machine hold the same after it.
    pub fn exchange(&mut self, peer: &mut Gate) {
        let t = self.next();
        assert!(exchange_until_quiet(&mut self.gate, peer, t, 8).quiet);
    }
}

/// Begins and confirms `memory.erase` for `key` at `log_place()` on `a`.
/// Runs one tick step so `erase_begin` lands (without assuming a network path port to peers).
pub fn confirm_erase_at_log(a: &mut Lab, key: &RowKey) {
    use core_gate::core_body::part_a::memory::ERASE;
    use core_gate::tick::TickBudget;
    use core_vault::log::log_place;

    let ans = a.call_at(OWNER, ERASE, key, log_place());
    if let CallAnswer::Held { held, receipt } = ans {
        done(a.answer(OWNER, held, core_checkin::Reply::ApproveOnce));
        let t = a.next();
        let report = a.gate.tick(t, TickBudget { max_steps: 1 });
        assert!(
            report
                .receipts
                .iter()
                .any(|r| r.call == receipt.call && r.end == core_gate::ReceiptEnd::Applied),
            "erase must apply after Owner confirmation: {:?}",
            report.receipts
        );
    } else {
        done(ans);
    }
}

/// The entity kept at `key`.
pub fn entity_of(key: &RowKey) -> EntityId {
    EntityId(Id::from_stored(&key.key).unwrap())
}

/// A call of `device` on another machine's Gate at `ms`, at the vault's own place.
pub fn call_on<T: Serialize>(
    gate: &mut Gate,
    device: &Device,
    verb: Name,
    args: &T,
    ms: u64,
) -> CallAnswer {
    call_on_at(gate, device, verb, args, vault_place(), ms)
}

/// A call of `device` on another machine's Gate at `ms`, at `place`.
pub fn call_on_at<T: Serialize>(
    gate: &mut Gate,
    device: &Device,
    verb: Name,
    args: &T,
    place: Place,
    ms: u64,
) -> CallAnswer {
    let call = CallId::of(&[b"on another machine", &ms.to_le_bytes()]);
    let input = frame_on(gate, &verb, encode(args), place);
    let req = CallReq {
        call,
        verb,
        input,
        presented: device.present(gate, call, at(ms)),
        for_whom: None,
        place,
    };
    gate.call(req, at(ms))
}

/// [`Lab::keep`] by `device` on another machine's Gate at `ms`, at the vault's own place.
pub fn keep_on(gate: &mut Gate, device: &Device, kind: Name, text: &str, ms: u64) -> RowKey {
    let record = record_input(kind, text, ms);
    done_as(call_on(gate, device, PUT_RECORD, &record, ms))
}

/// A record its writer states, which no other of that moment is.
pub fn record_input(kind: Name, text: &str, ms: u64) -> PutRecordInput {
    PutRecordInput {
        kind,
        ..stated_record(text, ms.to_le_bytes())
    }
}

pub(crate) fn stated_record(text: &str, origin: impl AsRef<[u8]>) -> PutRecordInput {
    PutRecordInput {
        kind: core_memory::shapes::KIND_RECORD,
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: origin.as_ref().to_vec(),
        occurred: None,
    }
}

pub fn word_query(table: Name, words: &str) -> SearchQuery {
    SearchQuery {
        words: Some(words.into()),
        vector: None,
        tables: vec![table],
        limit: 0,
        inside: Vec::new(),
    }
}

pub fn entity_input(
    kind: Name,
    origin: impl Into<Vec<u8>>,
    label: &str,
    level: u8,
) -> PutEntityInput {
    PutEntityInput {
        kind,
        origin: origin.into(),
        label: label.into(),
        fields: Default::default(),
        level,
        written_from: Vec::new(),
    }
}
