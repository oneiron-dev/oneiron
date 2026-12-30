//! The kit's side of a person's receiver in the foreground clock's handoff
//! (`host_node::clock::handoff`). It answers that exchange on the person's own protected socket and
//! keeps one durable receipt for each request. It is no executor: it never fetches, queues, draws
//! or pays, and an acceptance permits nobody to.
//!
//! `kit_services OP`. The launcher gives `ONEIRON_PROGRAM`, `ONEIRON_DOOR`, `ONEIRON_AS` and
//! `ONEIRON_KIT_PROFILE` (one JSON [`Profile`], readable by its owner alone); nothing else is read
//! from the environment.
//!
//! - `serve` answers each `Request` with one `Reply` until it is stopped.
//! - `show` prints each receipt and the stage it stands at. It calls nobody.
//! - `step` makes one pass over the receipts. One that was never presented is judged again from the
//!   start and presented to its one named service. A signed completion becomes its outcome. It
//!   prints one `{state, refs, reason}` line for each, refs in the order receipt, handoff, answer.
//!
//! The request is the lead's own pinned note, its text one JSON object in the form of its kind:
//! [`Fetch`], [`Order`] or [`Drawing`]. A field that no form names refuses it, so no request can
//! ask for a runtime or a benchmark, or for another card once one was refused.
//!
//! The handoff is a note in a private place of this receiver and that service. The service answers
//! with a note of its own about it, its text one [`Completion`].
use std::process::ExitCode;

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn main() -> ExitCode {
    receiver::main()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() -> ExitCode {
    eprintln!("the handoff exchange runs on Linux and macOS");
    ExitCode::FAILURE
}

#[cfg(target_os = "linux")]
use host_node::clock::handoff;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod receiver {
    use super::handoff::{
        Acceptance, Binding, Fault, ItemKey, Outcome, Reply, Request, Status, source_revision,
    };
    use core_base::fingerprint::{Id, Purpose};
    use core_base::hex;
    use core_base::register::Name;
    use core_rows::scope::{Moment, Place, Relation};
    use serde::de::DeserializeOwned;
    use serde::{Deserialize, Serialize};
    use serde_json::{Value, json};
    use std::collections::{BTreeMap, BTreeSet};
    use std::env;
    use std::ffi::OsString;
    use std::fs::{self, File, OpenOptions, Permissions};
    use std::io::{self, BufRead, BufReader, Read, Write};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::process::{Command, ExitCode, Stdio};
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, SystemTime};

    const DOOR_LIMIT: Duration = Duration::from_secs(20);
    const PEER_LIMIT: Duration = Duration::from_secs(2);
    const LINE_LIMIT: u64 = 1 << 20;
    // The clock carries no longer answer.
    const ANSWER_LIMIT: usize = 4096;
    const HANDOFF: &str = "service-handoff";
    const NOTICE: &str = "This receipt permits nothing. Before any effect, prove your own Grant \
        and Line hold at the Gate. Never retry an effect whose outcome is unknown.";

    /// Why a request goes no further: the exchange's own fault, and a fixed word quoting nothing.
    struct Stop {
        fault: Fault,
        why: &'static str,
        /// The request itself was refused. The refusal is kept, so what changes later (a Grant
        /// given, another card free) never turns it into an acceptance.
        last: bool,
    }

    fn refused(fault: Fault, why: &'static str) -> Stop {
        Stop {
            fault,
            why,
            last: true,
        }
    }
    fn not_now(fault: Fault, why: &'static str) -> Stop {
        Stop {
            fault,
            why,
            last: false,
        }
    }
    fn allow(ok: bool, why: &'static str) -> Result<(), Stop> {
        ok.then_some(()).ok_or(refused(Fault::Denied, why))
    }

    // ---- What the operator approved.

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Profile {
        vault: Id,
        place: Place,
        room: Id,
        /// The person this receiver is: the holder of the key in `ONEIRON_AS`.
        person: Id,
        /// The leads this receiver serves, each with the carrier of its clock.
        roster: Vec<Pair>,
        socket: PathBuf,
        /// An owner-only folder: the receipts.
        state: PathBuf,
        /// Words that mark a credential, a personal payload or a sealed file. No request hands one
        /// on, however its JSON spells it.
        deny: Vec<String>,
        services: Services,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Pair {
        lead: Id,
        carrier: Id,
    }

    /// One left out has no approved backend, and its requests are answered `Unavailable`.
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields, rename_all = "kebab-case")]
    struct Services {
        docs: Option<Approval<Docs>>,
        research: Option<Approval<Research>>,
        queue_order: Option<Approval<Queue>>,
        picture: Option<Approval<Picture>>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Approval<A> {
        terms: Terms,
        /// The end of the approval, and of a prepaid balance.
        expires: Moment,
        /// How many receipts one lead may have under these terms.
        share: usize,
        /// The provider is stopped.
        stopped: bool,
        allows: A,
    }

    /// What a receipt pins. A handoff under any other terms is refused.
    #[derive(Clone, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Terms {
        /// The one named operator, producer or service.
        service: Id,
        /// A place that only the service and this receiver share.
        exchange: Place,
        /// The power the service's own Grant must carry there.
        power: Name,
        account: String,
        /// `None`: the operation is free.
        charge: Option<Charge>,
    }

    /// A prepaid Line and the most that one operation may take from it, in that Line's unit.
    #[derive(Clone, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Charge {
        line: Id,
        price: u64,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Docs {
        /// Official documents and public references, each `https://host/path/`.
        sources: Vec<String>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Research {
        operations: BTreeSet<String>,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Queue {
        /// Each first-party workload, with the inputs that were cleared for it.
        workloads: BTreeMap<String, BTreeSet<String>>,
        /// Each card the account holds, with the end of that hold.
        cards: BTreeMap<String, Moment>,
        wait_ms: u64,
        /// Where checkpoints and results are kept, outside the vault: `scheme://store/`.
        store: String,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Picture {
        /// Whose own pinned note is an approved brief.
        approver: Id,
        targets: Vec<String>,
    }

    // ---- What a lead may ask, in the text of its note.

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields, rename_all = "lowercase")]
    enum Fetch {
        Docs { url: String },
        Research { operation: String, question: String },
    }

    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Order {
        workload: String,
        inputs: BTreeSet<String>,
        account: String,
        card: Card,
        checkpoint: String,
        result: String,
    }

    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields, rename_all = "lowercase")]
    enum Card {
        /// A card the account holds now.
        Held(String),
        /// Any card of the account, but only until this moment.
        Wait(Moment),
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Drawing {
        /// The approver's note, at the pin that was approved.
        brief: Id,
        pin: String,
        target: String,
    }

    // ---- What is kept, and what a service signs.

    #[derive(Clone, Serialize, Deserialize)]
    struct Receipt {
        accepted: Acceptance,
        text: Id,
        terms: Terms,
        /// The service's Grant that covered the operation. A later one does not stand in for it.
        grant: Id,
    }

    #[derive(Serialize, Deserialize)]
    struct Refusal {
        binding: Binding,
        text: Id,
        fault: Fault,
        why: String,
    }

    #[derive(Clone, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Handoff {
        note: Id,
        pin: String,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Completion {
        receipt: Id,
        handoff: Handoff,
        /// The Grant and the Line the effect ran under, and what it took.
        grant: Id,
        account: String,
        line: Option<Id>,
        spent: u64,
        /// `None`: the service cannot tell. The request then stays unknown.
        status: Option<Status>,
        text: String,
    }

    fn now() -> Moment {
        let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        Moment(since.map_or(u64::MAX, |d| d.as_millis() as u64))
    }

    fn current_uid() -> u32 {
        // SAFETY: geteuid has no arguments or preconditions.
        unsafe { libc::geteuid() }
    }

    fn digest(text: &str) -> Id {
        Id::of(Purpose::new("kit.services.text"), &[text.as_bytes()])
    }

    /// The logical request. Whatever else changes, it has one receipt or one refusal.
    fn name_of(key: &ItemKey) -> Id {
        let place = json!(key.place).to_string();
        Id::of(
            Purpose::new("kit.services.request"),
            &[
                &key.vault.to_stored(),
                place.as_bytes(),
                &key.room.to_stored(),
                key.kind.as_bytes(),
                &key.item.to_stored(),
            ],
        )
    }

    /// The receipt's id: every field of the binding, each framed by its length.
    fn receipt_of(b: &Binding) -> Id {
        let messages = json!(b.messages).to_string();
        Id::of(
            Purpose::new("kit.services.receipt"),
            &[
                &name_of(&b.key).to_stored(),
                &b.asker.to_stored(),
                &b.source,
                messages.as_bytes(),
                &b.lead.to_stored(),
                &b.carrier.to_stored(),
                &b.handler.to_stored(),
                &b.rule.to_stored(),
            ],
        )
    }

    /// A plain address under an approved prefix: no other host, no query, no way up.
    fn within(address: &str, prefix: &str) -> bool {
        let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.~/:".contains(&b);
        address.len() > prefix.len()
            && address.starts_with(prefix)
            && address.bytes().all(plain)
            && !address.contains("..")
    }

    impl Profile {
        fn sound(&self) -> bool {
            let s = &self.services;
            let terms: Vec<&Terms> = [
                s.docs.as_ref().map(|a| &a.terms),
                s.research.as_ref().map(|a| &a.terms),
                s.queue_order.as_ref().map(|a| &a.terms),
                s.picture.as_ref().map(|a| &a.terms),
            ]
            .into_iter()
            .flatten()
            .collect();
            let known = |id: Id| self.roster.iter().any(|p| p.lead == id || p.carrier == id);
            let apart = |a: &Place, b: &Place| a.relation(b) == Relation::Apart;
            // Two services never read each other's requests, and nobody in the room reads either.
            let private = terms.iter().enumerate().all(|(i, a)| {
                let alone = |b: &&Terms| a.service == b.service || apart(&a.exchange, &b.exchange);
                apart(&a.exchange, &self.place) && terms[..i].iter().all(alone)
            });
            let named = |t: &&Terms| t.service != self.person && !known(t.service);
            let docs = s.docs.iter().flat_map(|a| &a.allows.sources);
            let stores = s.queue_order.iter().map(|a| &a.allows.store);
            let targets = s.picture.iter().flat_map(|a| &a.allows.targets);
            private
                && terms.iter().all(named)
                && !known(self.person)
                && self.deny.iter().all(|word| !word.is_empty())
                && docs.clone().all(|p| p.starts_with("https://"))
                && docs.chain(stores).chain(targets).all(|p| p.ends_with('/'))
        }
    }

    // ---- The policy: no call, and nothing but its arguments.

    struct Brief {
        note: Id,
        pin: String,
        approver: Id,
    }

    /// An operation the operator approved for this text. The service's own authority is not in it.
    struct Permit<'a> {
        terms: &'a Terms,
        share: usize,
        asks: Value,
        brief: Option<Brief>,
    }

    fn form<T: DeserializeOwned>(text: &str) -> Result<T, Stop> {
        serde_json::from_str(text).map_err(|_| refused(Fault::Denied, "request-unreadable"))
    }

    fn open<A>(approval: &Option<Approval<A>>, now: Moment) -> Result<&Approval<A>, Stop> {
        let approval = approval
            .as_ref()
            .ok_or(refused(Fault::Unavailable, "no-approved-backend"))?;
        if approval.stopped {
            return Err(refused(Fault::Paused, "provider-stopped"));
        }
        allow(approval.expires > now, "approval-expired")?;
        Ok(approval)
    }

    fn permit<'a>(
        s: &'a Services,
        kind: &str,
        text: &str,
        now: Moment,
    ) -> Result<Permit<'a>, Stop> {
        fn of<A>(a: &Approval<A>, asks: Value, brief: Option<Brief>) -> Permit<'_> {
            Permit {
                terms: &a.terms,
                share: a.share,
                asks,
                brief,
            }
        }
        match kind {
            "fetch" => match form(text)? {
                Fetch::Docs { url } => {
                    let a = open(&s.docs, now)?;
                    let official = a.allows.sources.iter().any(|p| within(&url, p));
                    allow(official, "source-not-approved")?;
                    Ok(of(a, json!({"url": url}), None))
                }
                Fetch::Research {
                    operation,
                    question,
                } => {
                    let a = open(&s.research, now)?;
                    let named = a.allows.operations.contains(&operation);
                    allow(named, "operation-not-approved")?;
                    allow(!question.trim().is_empty(), "request-unreadable")?;
                    let asks = json!({"operation": operation, "question": question});
                    Ok(of(a, asks, None))
                }
            },
            "queue-order" => {
                let a = open(&s.queue_order, now)?;
                let order: Order = form(text)?;
                allow(order.account == a.terms.account, "account-forbidden")?;
                let cleared = a.allows.workloads.get(&order.workload);
                let cleared = cleared.ok_or(refused(Fault::Denied, "workload-not-first-party"))?;
                allow(order.inputs.is_subset(cleared), "inputs-not-clean")?;
                let card = match &order.card {
                    Card::Held(card) => a.allows.cards.get(card).is_some_and(|end| *end > now),
                    Card::Wait(until) => {
                        *until > now && until.0.saturating_sub(now.0) <= a.allows.wait_ms
                    }
                };
                allow(card, "card-forbidden")?;
                let kept = |r: &str| within(r, &a.allows.store);
                let outside = kept(&order.checkpoint) && kept(&order.result);
                allow(outside, "refs-not-external")?;
                Ok(of(a, json!(order), None))
            }
            "picture" => {
                let a = open(&s.picture, now)?;
                let drawing: Drawing = form(text)?;
                let target = &drawing.target;
                let approved = a.allows.targets.iter().any(|p| within(target, p));
                allow(approved, "target-not-approved")?;
                let brief = Brief {
                    note: drawing.brief,
                    pin: drawing.pin,
                    approver: a.allows.approver,
                };
                Ok(of(a, json!({"target": target}), Some(brief)))
            }
            _ => Err(refused(Fault::Unavailable, "no-approved-backend")),
        }
    }

    /// The Grants under which the named service may do the operation at `at`, as `grant.show` gives
    /// them: held by the service itself, for that exact power and place, narrowed nowhere and not
    /// ended. For a paid operation the Grant must also have an end, and a maximum on the fixed Line
    /// that is no less than the price. This is what the service may hold there, not a hold. Only
    /// the Line knows its holds, and the power to read them would let a receiver open Lines too.
    fn covers(shown: &Value, terms: &Terms, at: Moment) -> Vec<Id> {
        let covered = |entry: &Value| {
            let (grant, state) = (&entry[0], &entry[1]);
            let end = |e: &Value| {
                let taken = e["grant"] == grant["id"];
                taken.then(|| e["ended_at"].as_u64()).flatten()
            };
            let ended = shown["ends"].as_array()?.iter().find_map(end);
            let stood = state == "Standing" || ended.is_some_and(|end| end > at.0);
            let kind = grant["kind"].as_object().and_then(|k| k.values().next());
            let limit = kind.and_then(|k| {
                let end = k["ends"].as_u64();
                end.or_else(|| k["end"]["At"].as_u64())
            });
            let lasts = match limit {
                Some(end) => end > at.0,
                None => grant["kind"] == "Ordinary" && terms.charge.is_none(),
            };
            let pays = terms.charge.as_ref().is_none_or(|c| {
                let most = grant["line_maxima"][c.line.to_hex()].as_u64();
                most.is_some_and(|most| most >= c.price)
            });
            let powers = grant["powers"].as_array()?;
            let own = grant["holder"] == holder(terms.service)
                && powers.contains(&json!(terms.power))
                && grant["reach"] == json!({"At": terms.exchange})
                && grant["narrowings"] == json!([]);
            (own && stood && lasts && pays)
                .then(|| Id::deserialize(&grant["id"]).ok())
                .flatten()
        };
        let grants = shown["grants"].as_array().into_iter().flatten();
        grants.filter_map(covered).collect()
    }

    /// Whether the exchange is the service's and this receiver's alone: no standing Grant that
    /// `grant.show` gives reaches it and is anyone else's.
    fn private(shown: &Value, terms: &Terms, receiver: Id) -> bool {
        let reaches = |entry: &&Value| {
            let at = Place::deserialize(&entry[0]["reach"]["At"]);
            let near = at.is_ok_and(|at| at.relation(&terms.exchange) != Relation::Apart);
            entry[1] == "Standing" && near
        };
        let grants = shown["grants"].as_array().into_iter().flatten();
        let mut holders = grants.filter(reaches).map(|entry| &entry[0]["holder"]);
        let parties = [receiver, terms.service].map(holder);
        holders.all(|holder| parties.contains(holder))
    }

    fn holder(person: Id) -> Value {
        json!({"kind": "Person", "id": person})
    }

    // ---- The door: the linked program, under this receiver's own key.

    enum Miss {
        /// The door said no: nothing was done.
        Refused,
        /// It waits for the Owner's word. On a yes the vault makes the call by itself.
        Held,
        /// No answer that reads. The call may have landed.
        Unanswered,
    }

    impl From<Miss> for Stop {
        fn from(miss: Miss) -> Stop {
            match miss {
                Miss::Refused => not_now(Fault::Denied, "door-refused"),
                Miss::Held => not_now(Fault::Paused, "door-held"),
                Miss::Unanswered => not_now(Fault::Unavailable, "door-unanswered"),
            }
        }
    }

    struct Door {
        program: PathBuf,
        socket: OsString,
        folder: OsString,
    }

    impl Door {
        fn call(
            &self,
            person: Id,
            place: &Place,
            verb: &str,
            args: &Value,
            name: Option<&str>,
        ) -> Result<Value, Miss> {
            let place = json!(place);
            let mut child = Command::new(&self.program)
                .env_clear()
                .env("ONEIRON_DOOR", &self.socket)
                .arg("--as")
                .arg(&self.folder)
                .args(["call", verb, "--place", &place.to_string()])
                .arg("--args-stdin")
                .args(name.iter().flat_map(|name| ["--call", name]))
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| Miss::Refused)?;
            let (mut stdin, stdout) = (child.stdin.take(), child.stdout.take());
            let args = args.to_string();
            let (tell, told) = mpsc::channel();
            thread::spawn(move || {
                let _ = stdin.take().map(|mut s| s.write_all(args.as_bytes()));
                let mut text = String::new();
                let read = stdout.map(|mut s| s.read_to_string(&mut text));
                let _ = tell.send(matches!(read, Some(Ok(_))).then_some(text));
            });
            let text = told.recv_timeout(DOOR_LIMIT).ok().flatten();
            if text.is_none() {
                let _ = child.kill();
            }
            let _ = child.wait();
            let mut reply: Value = text
                .and_then(|text| serde_json::from_str(&text).ok())
                .ok_or(Miss::Unanswered)?;
            if reply["data"]["word"].is_string() {
                return Err(Miss::Refused);
            }
            let receipt = &reply["receipt"];
            match reply["answer"].as_str() {
                Some("held") => Err(Miss::Held),
                Some("done")
                    if receipt["verb"] == verb
                        && receipt["place"] == place
                        && receipt["actor"] == holder(person) =>
                {
                    Ok(reply["output"].take())
                }
                _ => Err(Miss::Unanswered),
            }
        }
    }

    fn read<T: DeserializeOwned>(value: &Value) -> Result<T, Stop> {
        T::deserialize(value).map_err(|_| not_now(Fault::Unavailable, "door-unreadable"))
    }

    // ---- The receipts, one write-once file for each stage of a request.

    struct Shelf(PathBuf);

    impl Shelf {
        fn path(&self, key: &ItemKey, stage: &str) -> PathBuf {
            self.0.join(format!("{}.{stage}", name_of(key).to_hex()))
        }

        fn get<T: DeserializeOwned>(&self, key: &ItemKey, stage: &str) -> Result<Option<T>, Stop> {
            Shelf::load(&self.path(key, stage))
                .map_err(|_| not_now(Fault::Unavailable, "receipts-unreadable"))
        }

        fn load<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
            match fs::read(path) {
                Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e),
            }
        }

        /// On disk before it returns. A stage already written is never written over.
        fn put(&self, key: &ItemKey, stage: &str, value: &impl Serialize) -> Result<(), Stop> {
            let path = self.path(key, stage);
            let write = || -> io::Result<()> {
                let draft = self.0.join(format!("{stage}.draft"));
                if draft.try_exists()? {
                    fs::remove_file(&draft)?;
                }
                let mut options = OpenOptions::new();
                let mut file = options
                    .create_new(true)
                    .write(true)
                    .mode(0o600)
                    .open(&draft)?;
                file.write_all(&serde_json::to_vec(value)?)?;
                file.sync_all()?;
                fs::hard_link(&draft, &path)?;
                fs::remove_file(&draft)?;
                File::open(&self.0)?.sync_all()
            };
            write().map_err(|_| not_now(Fault::Unavailable, "receipts-unwritable"))
        }

        /// Only for a call the door itself said it did not make.
        fn withdraw(&self, key: &ItemKey) -> Result<(), Stop> {
            fs::remove_file(self.path(key, "intent"))
                .and_then(|()| File::open(&self.0)?.sync_all())
                .map_err(|_| not_now(Fault::Unavailable, "receipts-unwritable"))
        }

        /// Every receipt, in the order of its file name. One that does not read, or that is not the
        /// receipt of its own binding, stops the run: a share must never be counted short.
        fn receipts(&self) -> Result<Vec<Receipt>, Stop> {
            let list = || -> io::Result<Vec<Receipt>> {
                let mut paths = Vec::new();
                for entry in fs::read_dir(&self.0)? {
                    let path = entry?.path();
                    if path.extension().is_some_and(|e| e == "receipt") {
                        paths.push(path);
                    }
                }
                paths.sort();
                let mut kept = Vec::new();
                for path in paths {
                    let receipt: Receipt = Shelf::load(&path)?.ok_or(io::ErrorKind::NotFound)?;
                    let binding = &receipt.accepted.binding;
                    if receipt.accepted.receipt != receipt_of(binding)
                        || path != self.path(&binding.key, "receipt")
                    {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    kept.push(receipt);
                }
                Ok(kept)
            };
            list().map_err(|_| not_now(Fault::Unavailable, "receipts-unreadable"))
        }

        /// Held while the process runs: one `serve` writes receipts, one `step` moves them on.
        fn lock(&self, op: &str) -> io::Result<File> {
            let mut options = OpenOptions::new();
            let file = options
                .create(true)
                .write(true)
                .truncate(false)
                .mode(0o600)
                .open(self.0.join(format!("{op}.lock")))?;
            file.try_lock()?;
            Ok(file)
        }
    }

    // ---- The receiver.

    /// A note at exactly the place it was read at, as its one writer left it.
    struct Note {
        id: Id,
        kind: String,
        tags: BTreeSet<String>,
        about: Vec<Id>,
        writer: Id,
        written: Moment,
        pin: String,
        text: String,
    }

    /// A request as the vault holds it now, in the terms of the exchange.
    struct Pinned {
        binding: Binding,
        text: String,
    }

    /// A request that passed every check just now. Only [`Receiver::clear`] makes one, and
    /// [`Receiver::present`] takes nothing less: a receipt alone cannot reach a service.
    struct Cleared {
        terms: Terms,
        share: usize,
        asks: Value,
        grants: Vec<Id>,
    }

    struct Receiver {
        profile: Profile,
        door: Door,
        shelf: Shelf,
    }

    impl Receiver {
        /// The protected launch. `None` when any part of it is missing, loose or unsound.
        fn launch() -> Option<Receiver> {
            let var = |name: &str| env::var_os(name).filter(|value| !value.is_empty());
            let door = Door {
                program: PathBuf::from(var("ONEIRON_PROGRAM")?),
                socket: var("ONEIRON_DOOR")?,
                folder: var("ONEIRON_AS")?,
            };
            let path = PathBuf::from(var("ONEIRON_KIT_PROFILE")?);
            let uid = current_uid();
            let own = |path: &Path| {
                let meta = path.symlink_metadata().ok()?;
                (meta.uid() == uid && meta.mode() & 0o077 == 0).then_some(meta)
            };
            (door.program.is_absolute() && path.is_absolute() && own(&path)?.is_file())
                .then_some(())?;
            let profile: Profile = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
            let real = |path: &Path| path.canonicalize().is_ok_and(|p| p == path);
            let (state, folder) = (&profile.state, profile.socket.parent()?);
            let kept = own(state)?.is_dir() && real(state) && own(folder)?.is_dir() && real(folder);
            (kept && profile.sound()).then(|| Receiver {
                shelf: Shelf(profile.state.clone()),
                door,
                profile,
            })
        }

        fn ask(&self, place: &Place, verb: &str, args: Value) -> Result<Value, Stop> {
            Ok(self
                .door
                .call(self.profile.person, place, verb, &args, None)?)
        }

        /// A note is evidence only when it is active, has one pin, was written and last edited by
        /// one person, and sits at `place` itself.
        fn note(&self, place: &Place, id: Id) -> Result<Note, Stop> {
            let view = self.ask(place, "notes.brief.view", json!({"note": id}))?;
            let seen = &view["note"];
            let row = self.ask(place, "memory.read_row", seen["key"].clone())?;
            let sole = seen["note"] == json!(id)
                && seen["status"] == "Active"
                && seen["writer"] == seen["editor"]
                && row["row"]["place"] == json!(place);
            if !sole {
                return Err(not_now(Fault::Mismatch, "note-not-pinned"));
            }
            Ok(Note {
                id,
                kind: read(&seen["kind"])?,
                tags: read(&seen["tags"])?,
                about: read(&seen["about"])?,
                writer: read(&seen["writer"])?,
                written: read(&seen["written"])?,
                pin: read(&seen["pin"])?,
                text: read(&view["text"])?,
            })
        }

        /// The binding this request has by the vault's own word: the Owner's route to this person,
        /// the open item, and the lead's own pinned note.
        fn pinned(&self, key: &ItemKey) -> Result<Pinned, Stop> {
            let p = &self.profile;
            let differs = |why| not_now(Fault::Mismatch, why);
            let asks = self.ask(&p.place, "talk.read.place_asks", json!({"room": p.room}))?;
            let named = |list: &str| {
                let mut entries = asks[list].as_array().into_iter().flatten();
                entries.find(|entry| entry["id"] == json!(key.item))
            };
            let (Some(item), Some(ruled)) = (named("items"), named("decisions")) else {
                return Err(differs("request-not-open"));
            };
            let route = &ruled["decision"]["Route"];
            if route["room"] != json!(p.room) || route["handler"] != json!({"Person": p.person}) {
                return Err(not_now(Fault::Denied, "not-routed-here"));
            }
            let lead: Id = read(&route["lead"])?;
            let pair = p.roster.iter().find(|pair| pair.lead == lead);
            let pair = pair.ok_or(not_now(Fault::Denied, "not-on-the-roster"))?;
            let note = self.note(&p.place, key.item)?;
            let tag = format!("request-{}", key.kind);
            let own = note.writer == lead
                && item["asker"] == json!(lead)
                && item["kind"] == key.kind
                && item["text"] == note.text
                && note.kind == "observation"
                && note.tags.contains("request")
                && note.tags.contains(&tag);
            if !own {
                return Err(differs("request-not-pinned"));
            }
            let messages: Vec<Id> = read(&item["messages"])?;
            let at = read(&item["at"])?;
            let source = source_revision(key.item, &key.kind, at, lead, &note.text, &messages);
            let binding = Binding {
                key: key.clone(),
                asker: lead,
                source,
                messages,
                lead,
                carrier: pair.carrier,
                handler: p.person,
                rule: read(&ruled["revision"])?,
            };
            Ok(Pinned {
                binding,
                text: note.text,
            })
        }

        fn screen(&self, text: &str) -> Result<(), Stop> {
            let marked = self.profile.deny.iter().any(|word| text.contains(word));
            allow(!marked, "screened")
        }

        /// Every string in it, as its reader gets it: a JSON escape spells a word that the text of
        /// the JSON never shows.
        fn screen_each(&self, value: &Value) -> Result<(), Stop> {
            let each = |inner: &Value| self.screen_each(inner);
            match value {
                Value::String(text) => self.screen(text),
                Value::Array(items) => items.iter().try_for_each(each),
                Value::Object(fields) => fields.values().try_for_each(each),
                _ => Ok(()),
            }
        }

        /// The operator's policy, the approved brief, and the service's own authority, all as they
        /// stand now.
        fn clear(&self, seen: &Pinned) -> Result<Cleared, Stop> {
            let p = &self.profile;
            self.screen(&seen.text)?;
            // Before the policy, so a word is answered alike however it is spelled. A text that
            // does not read has no strings, and the policy refuses it.
            let said: Value = serde_json::from_str(&seen.text).unwrap_or_default();
            self.screen_each(&said)?;
            let permit = permit(&p.services, &seen.binding.key.kind, &seen.text, now())?;
            let mut asks = permit.asks;
            if let Some(brief) = permit.brief {
                let note = self.note(&p.place, brief.note)?;
                let approved = note.writer == brief.approver && note.pin == brief.pin;
                allow(approved, "brief-not-approved")?;
                self.screen(&note.text)?;
                asks["brief"] = json!({"note": note.id, "pin": note.pin, "text": note.text});
            }
            // The very strings handed over, too: a form may spell one anew, as it does an id.
            self.screen_each(&asks)?;
            let shown = self.ask(&permit.terms.exchange, "grant.show", Value::Null)?;
            let grants = covers(&shown, permit.terms, now());
            allow(!grants.is_empty(), "service-not-authorized")?;
            let private = private(&shown, permit.terms, p.person);
            allow(private, "exchange-not-private")?;
            Ok(Cleared {
                terms: permit.terms.clone(),
                share: permit.share,
                asks,
                grants,
            })
        }

        fn accept(&self, binding: &Binding, text: &str) -> Result<Reply, Stop> {
            let seen = self.pinned(&binding.key)?;
            if seen.binding != *binding || seen.text != text {
                return Err(not_now(Fault::Mismatch, "source-changed"));
            }
            let clear = self.clear(&seen)?;
            let kept = self.shelf.receipts()?;
            let had = kept
                .iter()
                .filter(|r| r.accepted.binding.lead == binding.lead && r.terms == clear.terms);
            allow(had.count() < clear.share, "share-spent")?;
            let accepted = Acceptance {
                binding: binding.clone(),
                receipt: receipt_of(binding),
            };
            let receipt = Receipt {
                accepted: accepted.clone(),
                text: digest(text),
                terms: clear.terms,
                grant: clear.grants[0],
            };
            self.shelf.put(&binding.key, "receipt", &receipt)?;
            Ok(Reply::Accepted(accepted))
        }

        /// One durable answer for each logical request. The same request again is answered from
        /// disk; any other content under its name is a mismatch and moves nothing.
        fn judge(&self, request: &Request) -> Result<Reply, Stop> {
            let p = &self.profile;
            let key = match request {
                Request::Lookup(key) => key,
                Request::Accept { binding, .. } => &binding.key,
            };
            if key.vault != p.vault || key.place != p.place || key.room != p.room {
                return Err(not_now(Fault::Mismatch, "another-place"));
            }
            let same = |b: &Binding, t: Id| match request {
                Request::Lookup(_) => true,
                Request::Accept { binding, text } => b == binding && t == digest(text),
            };
            if let Some(kept) = self.shelf.get::<Receipt>(key, "receipt")? {
                if !same(&kept.accepted.binding, kept.text) {
                    return Err(not_now(Fault::Mismatch, "source-changed"));
                }
                let outcome = self.shelf.get(key, "outcome")?;
                return Ok(outcome.map_or(Reply::Accepted(kept.accepted), Reply::Finished));
            }
            if let Some(kept) = self.shelf.get::<Refusal>(key, "refusal")? {
                let same = same(&kept.binding, kept.text);
                let fault = if same { kept.fault } else { Fault::Mismatch };
                return Ok(Reply::Refused(fault));
            }
            let Request::Accept { binding, text } = request else {
                return Ok(Reply::Missing);
            };
            let judged = self.accept(binding, text);
            if let Err(stop) = &judged
                && stop.last
            {
                let refusal = Refusal {
                    binding: binding.clone(),
                    text: digest(text),
                    fault: stop.fault.clone(),
                    why: stop.why.to_owned(),
                };
                self.shelf.put(key, "refusal", &refusal)?;
            }
            judged
        }

        /// Presents a cleared request to its one named service, once. The intent is on disk before
        /// the call. After a call left held or unanswered it is looked for, never made again.
        fn present(&self, kept: &Receipt, clear: Cleared) -> Result<Handoff, Stop> {
            let key = &kept.accepted.binding.key;
            let receipt = kept.accepted.receipt;
            let text = json!({
                "receipt": receipt,
                "kind": key.kind,
                "source": hex::encode(&kept.accepted.binding.source),
                "asks": clear.asks,
                "terms": clear.terms,
                "grant": kept.grant,
                "notice": NOTICE,
            })
            .to_string();
            let args = json!({
                "kind": "observation",
                "title": title(receipt),
                "text": text,
                "tags": [HANDOFF],
                "about": [],
                "overrides": {"extraction": "disabled"},
                "source": "Observed",
                "written_from": [],
                "origin": receipt.to_stored().to_vec(),
            });
            self.shelf.put(key, "intent", &digest(&text))?;
            let name = title(receipt);
            let place = &kept.terms.exchange;
            let person = self.profile.person;
            match self
                .door
                .call(person, place, "notes.create", &args, Some(&name))
            {
                Ok(made) => {
                    let handoff = Handoff {
                        note: read(&made["note"])?,
                        pin: read(&made["pin"])?,
                    };
                    self.shelf.put(key, "handoff", &handoff)?;
                    Ok(handoff)
                }
                // The one answer after which nothing can land any more.
                Err(Miss::Refused) => {
                    self.shelf.withdraw(key)?;
                    Err(Miss::Refused.into())
                }
                Err(Miss::Held) => Err(Miss::Held.into()),
                Err(Miss::Unanswered) => Err(not_now(Fault::Unknown, "handoff-unknown")),
            }
        }

        /// The handoff that a held or unanswered call may have left, by the vault's own word.
        fn recover(&self, kept: &Receipt, intent: Id) -> Result<Handoff, Stop> {
            let unknown = || not_now(Fault::Unknown, "handoff-unknown");
            let place = &kept.terms.exchange;
            let query = json!({"kind": null, "tag": HANDOFF, "about": null, "count": null});
            let listed = self
                .ask(place, "notes.list", query)
                .map_err(|_| unknown())?;
            let title = title(kept.accepted.receipt);
            let person = self.profile.person;
            for seen in listed.as_array().into_iter().flatten() {
                if seen["title"] != title || seen["writer"] != json!(person) {
                    continue;
                }
                let Ok(note) = read(&seen["note"]).and_then(|id| self.note(place, id)) else {
                    continue;
                };
                if note.writer == person && digest(&note.text) == intent {
                    let handoff = Handoff {
                        note: note.id,
                        pin: note.pin,
                    };
                    self.shelf
                        .put(&kept.accepted.binding.key, "handoff", &handoff)?;
                    return Ok(handoff);
                }
            }
            Err(unknown())
        }

        fn hand_over(&self, kept: &Receipt) -> Result<Handoff, Stop> {
            let key = &kept.accepted.binding.key;
            if let Some(handoff) = self.shelf.get(key, "handoff")? {
                return Ok(handoff);
            }
            if let Some(intent) = self.shelf.get(key, "intent")? {
                return self.recover(kept, intent);
            }
            let seen = self.pinned(key)?;
            if seen.binding != kept.accepted.binding {
                return Err(not_now(Fault::Mismatch, "request-changed"));
            }
            let clear = self.clear(&seen)?;
            allow(clear.terms.account == kept.terms.account, "account-changed")?;
            allow(clear.terms == kept.terms, "terms-changed")?;
            allow(clear.grants.contains(&kept.grant), "service-not-authorized")?;
            self.present(kept, clear)
        }

        /// The named service's own signed word on exactly this receipt and handoff, under the
        /// Grant, the account and the Line the receipt names, given while that Grant stood.
        fn signed(
            &self,
            kept: &Receipt,
            handoff: &Handoff,
            note: &Note,
            shown: &Value,
        ) -> Option<Completion> {
            let said: Completion = serde_json::from_str(&note.text).ok()?;
            let (terms, charge) = (&kept.terms, kept.terms.charge.as_ref());
            let bound = note.writer == terms.service
                && note.about == [handoff.note]
                && said.receipt == kept.accepted.receipt
                && said.handoff == *handoff
                && said.grant == kept.grant
                && said.account == terms.account
                && said.line == charge.map(|c| c.line)
                && said.spent <= charge.map_or(0, |c| c.price)
                && covers(shown, terms, note.written).contains(&kept.grant);
            let plain = !said.text.trim().is_empty()
                && said.text.len() <= ANSWER_LIMIT
                && !said.text.contains(char::is_control)
                && self.screen(&said.text).is_ok();
            (bound && plain).then_some(said)
        }

        /// Takes the first definite completion the service signed, whichever pass finds it.
        fn collect(&self, kept: &Receipt, handoff: &Handoff) -> Result<Id, Stop> {
            let key = &kept.accepted.binding.key;
            let place = &kept.terms.exchange;
            let query = json!({"kind": null, "tag": null, "about": handoff.note, "count": null});
            let listed = self.ask(place, "notes.list", query)?;
            let shown = self.ask(place, "grant.show", Value::Null)?;
            let (mut settled, mut unsure) = (Vec::new(), false);
            for seen in listed.as_array().into_iter().flatten() {
                if seen["writer"] != json!(kept.terms.service) {
                    continue;
                }
                let Ok(note) = read(&seen["note"]).and_then(|id| self.note(place, id)) else {
                    continue;
                };
                let Some(said) = self.signed(kept, handoff, &note, &shown) else {
                    continue;
                };
                let Some(status) = said.status else {
                    unsure = true;
                    continue;
                };
                let outcome = Outcome {
                    accepted: kept.accepted.clone(),
                    answer: note.id,
                    status,
                    text: said.text,
                };
                settled.push((note.written, note.id, outcome));
            }
            let first = settled.into_iter().min_by_key(|(at, id, _)| (*at, *id));
            match first {
                Some((_, answer, outcome)) => {
                    self.shelf.put(key, "outcome", &outcome)?;
                    Ok(answer)
                }
                None if unsure => Err(not_now(Fault::Unknown, "service-unsure")),
                None => Err(not_now(Fault::Paused, "service-not-finished")),
            }
        }

        fn advance(&self, kept: &Receipt) -> Value {
            let mut refs = vec![kept.accepted.receipt];
            let mut walk = || -> Result<(), Stop> {
                let key = &kept.accepted.binding.key;
                let handoff = self.hand_over(kept)?;
                refs.push(handoff.note);
                refs.push(match self.shelf.get::<Outcome>(key, "outcome")? {
                    Some(outcome) => outcome.answer,
                    None => self.collect(kept, &handoff)?,
                });
                Ok(())
            };
            let stop = walk().err();
            let state = match stop.as_ref().map(|stop| &stop.fault) {
                None => "done",
                Some(Fault::Unknown) => "unknown",
                Some(Fault::Paused | Fault::Unavailable) => "waiting",
                Some(_) => "refused",
            };
            json!({"state": state, "refs": refs, "reason": stop.map(|stop| stop.why)})
        }

        fn step(&self) -> io::Result<()> {
            let _alone = self.shelf.lock("step")?;
            for kept in self.receipts()? {
                println!("{}", self.advance(&kept));
            }
            Ok(())
        }

        fn show(&self) -> io::Result<()> {
            for kept in self.receipts()? {
                let key = &kept.accepted.binding.key;
                let has = |stage: &str| self.shelf.path(key, stage).exists();
                let stage = match () {
                    () if has("outcome") => "finished",
                    () if has("handoff") => "presented",
                    () if has("intent") => "unknown",
                    () => "accepted",
                };
                println!("{}", json!({"stage": stage, "receipt": kept}));
            }
            Ok(())
        }

        fn receipts(&self) -> io::Result<Vec<Receipt>> {
            self.shelf
                .receipts()
                .map_err(|stop| io::Error::other(stop.why))
        }

        /// Each request is judged by the profile as it stands then: a stop or a new account counts
        /// at once. A request is judged and kept whole even when the clock has stopped waiting; it
        /// finds the receipt by its next lookup.
        fn serve(&self) -> io::Result<()> {
            let _alone = self.shelf.lock("serve")?;
            let socket = &self.profile.socket;
            // Under the lock, a socket at this path is one that a stopped run left.
            if fs::symlink_metadata(socket).is_ok_and(|m| m.file_type().is_socket()) {
                fs::remove_file(socket)?;
            }
            let listener = UnixListener::bind(socket)?;
            fs::set_permissions(socket, Permissions::from_mode(0o600))?;
            for stream in listener.incoming() {
                let _ = stream.and_then(|stream| self.converse(&stream));
            }
            Ok(())
        }

        fn converse(&self, mut stream: &UnixStream) -> io::Result<()> {
            stream.set_read_timeout(Some(PEER_LIMIT))?;
            stream.set_write_timeout(Some(PEER_LIMIT))?;
            let mut line = String::new();
            if BufReader::new(stream.take(LINE_LIMIT)).read_line(&mut line)? == 0 {
                return Ok(());
            }
            let current = Receiver::launch().filter(|r| r.profile.state == self.profile.state);
            let judged = match (peer_uid(stream)? == current_uid(), exact(&line), current) {
                (false, ..) => Err(not_now(Fault::Denied, "another-user")),
                (_, None, _) => Err(not_now(Fault::Mismatch, "request-unreadable")),
                (.., None) => Err(not_now(Fault::Unavailable, "profile-unsound")),
                (_, Some(request), Some(receiver)) => receiver.judge(&request),
            };
            let reply = judged.unwrap_or_else(|stop| Reply::Refused(stop.fault));
            stream.write_all(format!("{}\n", json!(reply)).as_bytes())
        }
    }

    fn title(receipt: Id) -> String {
        format!("{HANDOFF} {}", receipt.to_hex())
    }

    /// A request that says its own fields once each and nothing more.
    fn exact(line: &str) -> Option<Request> {
        let request: Request = serde_json::from_str(line).ok()?;
        let raw: Value = serde_json::from_str(line).ok()?;
        (raw == json!(request)).then_some(request)
    }

    #[cfg(target_os = "macos")]
    fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
        let (mut uid, mut gid) = (0, 0);
        // SAFETY: the socket is live and both outputs are writable.
        if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(uid)
    }

    #[cfg(target_os = "linux")]
    fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
        unsafe extern "C" {
            fn getsockopt(fd: i32, level: i32, opt: i32, value: *mut u32, len: *mut u32) -> i32;
        }
        const SOL_SOCKET: i32 = 1;
        const SO_PEERCRED: i32 = 17;
        let mut cred = [0u32; 3];
        let mut len = size_of_val(&cred) as u32;
        let fd = stream.as_raw_fd();
        // SAFETY: a live descriptor; Linux's ucred is pid, uid and gid, one 32-bit word each.
        let rc =
            unsafe { getsockopt(fd, SOL_SOCKET, SO_PEERCRED, cred.as_mut_ptr(), &raw mut len) };
        if rc != 0 || len as usize != size_of_val(&cred) {
            return Err(io::Error::last_os_error());
        }
        Ok(cred[1])
    }

    pub fn main() -> ExitCode {
        let args: Vec<String> = env::args().skip(1).collect();
        let Some(receiver) = Receiver::launch() else {
            eprintln!("kit_services: invalid-launch");
            return ExitCode::from(2);
        };
        let run = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            ["serve"] => receiver.serve(),
            ["show"] => receiver.show(),
            ["step"] => receiver.step(),
            _ => {
                eprintln!("usage: kit_services serve | show | step");
                return ExitCode::from(2);
            }
        };
        match run {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("kit_services: {e}");
                ExitCode::FAILURE
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn kit_services_peer_uid_matches_current_euid_on_unix_socketpair() {
            let (stream, _peer) = UnixStream::pair().unwrap();
            // SAFETY: geteuid has no arguments or preconditions.
            let expected = unsafe { libc::geteuid() };
            assert_eq!(peer_uid(&stream).unwrap(), expected);
            assert_eq!(current_uid(), expected);
        }

        fn id(byte: u8) -> Id {
            let mut raw = [byte; 33];
            raw[0] = 1;
            Id::from_stored(&raw).unwrap()
        }

        fn terms() -> Terms {
            Terms {
                service: id(21),
                exchange: Place::whole_world(id(22)),
                power: Name::new("gpu.order"),
                account: "own".into(),
                charge: None,
            }
        }

        fn binding() -> Binding {
            Binding {
                key: ItemKey {
                    vault: id(1),
                    place: Place::whole_world(id(2)),
                    room: id(3),
                    kind: "fetch".into(),
                    item: id(4),
                },
                asker: id(5),
                source: [9; 32],
                messages: vec![id(6)],
                lead: id(5),
                carrier: id(8),
                handler: id(9),
                rule: id(10),
            }
        }

        // Guards against uncleared inputs being staged by the external queue service.
        #[test]
        fn queue_order_names_only_inputs_cleared_for_its_workload() {
            let services = Services {
                docs: None,
                research: None,
                picture: None,
                queue_order: Some(Approval {
                    terms: terms(),
                    expires: Moment(10_000),
                    share: 4,
                    stopped: false,
                    allows: Queue {
                        workloads: BTreeMap::from([(
                            "bench".to_string(),
                            BTreeSet::from(["trays".to_string()]),
                        )]),
                        cards: BTreeMap::from([("card-7".to_string(), Moment(9_000))]),
                        wait_ms: 3_600_000,
                        store: "hub://lab/".into(),
                    },
                }),
            };
            let order = |inputs: Value| {
                json!({"workload":"bench", "inputs":inputs, "account":"own",
                    "card":{"held":"card-7"},
                    "checkpoint":"hub://lab/run/checkpoint",
                    "result":"hub://lab/run/result"})
                .to_string()
            };
            assert!(
                permit(
                    &services,
                    "queue-order",
                    &order(json!(["trays"])),
                    Moment(1_000)
                )
                .is_ok()
            );
            let stop = permit(
                &services,
                "queue-order",
                &order(json!(["trays", "inbox"])),
                Moment(1_000),
            )
            .err()
            .expect("an uncleared input is refused");
            assert_eq!(stop.why, "inputs-not-clean");
            assert_eq!(stop.fault, Fault::Denied);
        }

        // Guards against a share being counted settled on another binding's receipt.
        #[test]
        fn receipt_file_counts_only_when_it_is_the_receipt_of_its_binding() {
            let binding = binding();
            let receipt = |accepted: Id| Receipt {
                accepted: Acceptance {
                    binding: binding.clone(),
                    receipt: accepted,
                },
                text: id(31),
                terms: terms(),
                grant: id(32),
            };
            for (held, counts) in [
                (receipt(receipt_of(&binding)), true),
                (receipt(id(99)), false),
            ] {
                let dir = tempfile::tempdir().unwrap();
                let shelf = Shelf(dir.path().to_path_buf());
                assert!(shelf.put(&binding.key, "receipt", &held).is_ok());
                assert_eq!(shelf.receipts().is_ok(), counts);
            }
        }
    }
}

// The foreground clock is Linux-only. On macOS use just its wire types and source
// fingerprint (src/clock/handoff.rs), without pulling in the controller.
#[cfg(target_os = "macos")]
mod handoff {
    use core_base::Id;
    use core_rows::scope::{Moment, Place};
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct ItemKey {
        pub vault: Id,
        pub place: Place,
        pub room: Id,
        pub kind: String,
        pub item: Id,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Binding {
        pub key: ItemKey,
        pub asker: Id,
        pub source: [u8; 32],
        pub messages: Vec<Id>,
        pub lead: Id,
        pub carrier: Id,
        pub handler: Id,
        pub rule: Id,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Acceptance {
        pub binding: Binding,
        pub receipt: Id,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Status {
        Done,
        Failed,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Outcome {
        pub accepted: Acceptance,
        pub answer: Id,
        pub status: Status,
        pub text: String,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Request {
        Lookup(ItemKey),
        Accept { binding: Binding, text: String },
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Reply {
        Missing,
        Accepted(Acceptance),
        Finished(Outcome),
        Refused(Fault),
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Fault {
        Mismatch,
        Denied,
        Paused,
        NoReceiver,
        Unavailable,
        Unknown,
    }

    /// Fingerprint the full A1 source, independently of the Owner rule.
    pub fn source_revision(
        item: Id,
        kind: &str,
        at: Moment,
        asker: Id,
        text: &str,
        messages: &[Id],
    ) -> [u8; 32] {
        let bytes = postcard::to_allocvec(&(item, kind, at, asker, text, messages))
            .expect("source fields are plain postcard data");
        core_base::fingerprint::file_hash(&bytes)
    }
}
