//! What the pack's tests in a real vault share: a code host on this machine's loopback that answers as the code
//! host's issue API does, the REAL packs the pack leans on (tasks, self-heal, hubs) installed beside it, and the
//! pack's verbs as a test calls them. The machine, its rooted vault, the Owner's calls, the ticks, the member and
//! the scan of the stored rows are `proofs-host`'s. Every login is made up; no request goes to another machine.

#![allow(dead_code)]

use crate::shelf;
use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::{ActInput, Recipient, RecipientRole};
use core_secret::KeyHandle;
use core_secret::broker::{Binding, Destination, Placement};
use pack_hubs::forms::{HubDone, HubKind, HubPin, HubPut, HubSyncPolicy, HubTrust, PackageDone, PackageFile, RefArgs, RefSet};
use pack_maker_feedback::forms::*;
use pack_maker_feedback::{body, bundle_record_key, declaration, maker_of_hub, verbs};
use pack_self_heal::forms::{ReportArgs, Reported};
use pack_self_heal::issue::{IssueCategory, ProposedFix};
#[allow(unused_imports)]
pub use proofs_host::{Build, decode, done, refused};
use proofs_host::{Answer, Route, Seen, Service};
use serde_json::json;
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex};

const TEST: Purpose = Purpose::new("feedback.gate_test");
/// The code host of the pack's request table, and the repository a maker's binding names.
pub const CODE_HOST: &str = "api.github.com";
pub const ISSUES_PATH: &str = "/repos/acme/skills/issues";
/// A made-up token: never a real one.
pub const TOKEN: &[u8] = b"stand-in-token-0001";
pub const REF: &str = "skills/heron-ledger";
/// Words found nowhere else: the note of the report and its proposed fix.
pub const NOTE: &str = "The heron ledger miscounts the quillfeather herons at dusk";
pub const PROBLEM: &str = "the tally skips the zanzibar shore";
pub const FIX: &str = "count the zanzibar shore before the reeds";

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// What the code host holds. A test changes it between calls.
#[derive(Default)]
pub struct Far {
    /// The body of every issue it took, in order.
    pub filed: Vec<Vec<u8>>,
    /// Whether the repository's issues are switched off: it answers 410, as the code host does.
    pub issues_disabled: bool,
    /// Whether the repository is not there (or not shown to the token): it answers 404, as the code host does.
    pub repository_not_found: bool,
    /// Whether the code host's front fails AFTER the issue was filed: the issue stands and the answer is 502,
    /// as the code host answers a failure behind its gateway.
    pub bad_gateway_after_filing: bool,
}

/// The code host's one route as its issue API answers: 401 without the token, 404 for a repository that is not
/// there, 410 for a repository whose issues are disabled, 422 for a body with no title, 201 with the new issue's
/// id and number; and 502 with `{"message": "Server Error"}` when its gateway fails, here after the filing.
fn routes(far: &Arc<Mutex<Far>>) -> Vec<Route> {
    let far = far.clone();
    vec![Route::new("POST", ISSUES_PATH, move |seen: &Seen| {
        let mut far = far.lock().expect("the code host");
        if seen.header("authorization") != Some("Bearer stand-in-token-0001") {
            return Answer::new(401, json!({ "message": "Requires authentication", "documentation_url": "https://docs.github.com/rest/issues/issues#create-an-issue", "status": "401" }).to_string());
        }
        if far.repository_not_found {
            return Answer::new(404, json!({ "message": "Not Found", "documentation_url": "https://docs.github.com/rest/issues/issues#create-an-issue", "status": "404" }).to_string());
        }
        if far.issues_disabled {
            return Answer::new(410, json!({ "message": "Issues are disabled for this repo", "documentation_url": "https://docs.github.com/v3/issues/", "status": "410" }).to_string());
        }
        let Some(title) = serde_json::from_slice::<serde_json::Value>(&seen.body).ok().and_then(|body| body.get("title")?.as_str().map(str::to_string)) else {
            return Answer::new(422, json!({ "message": "Validation Failed", "errors": [{ "resource": "Issue", "code": "missing_field", "field": "title" }], "status": "422" }).to_string());
        };
        far.filed.push(seen.body.clone());
        if far.bad_gateway_after_filing {
            return Answer::new(502, json!({ "message": "Server Error" }).to_string());
        }
        let number = far.filed.len();
        Answer::new(201, json!({ "id": 4_000_000 + number, "number": number, "title": title, "state": "open", "html_url": format!("https://github.com/acme/skills/issues/{number}") }).to_string())
    })]
}

/// The code host, started on this machine's loopback.
pub fn code_host(far: &Arc<Mutex<Far>>) -> Service {
    Service::start(routes(far))
}

/// A maker's own inbox: a host the pack's request table does not name.
pub const INBOX_HOST: &str = "maker-inbox.example";
pub const INBOX_PATH: &str = "/v1/feedback";

/// A maker's inbox as the old open inbox answers a landed body: 202 and `{"received": true}`
/// (old `crates/oneiron-server/src/api/feedback_inbox.rs`).
fn inbox_routes() -> Vec<Route> {
    vec![Route::new("POST", INBOX_PATH, |_: &Seen| Answer::new(202, json!({ "received": true }).to_string()))]
}

pub struct Vault {
    vault: proofs_host::Vault,
    pub service: Service,
    pub inbox: Service,
    pub far: Arc<Mutex<Far>>,
    pub held: shelf::Held,
}

impl Deref for Vault {
    type Target = proofs_host::Vault;
    fn deref(&self) -> &proofs_host::Vault {
        &self.vault
    }
}

impl DerefMut for Vault {
    fn deref_mut(&mut self) -> &mut proofs_host::Vault {
        &mut self.vault
    }
}

/// A bundle as a test follows it: the issue it is about, the maker, and what the preview answered.
pub struct Kept {
    pub issue: Id,
    pub maker: Id,
    pub previewed: Previewed,
}

/// The real hubs pack fetches a package from a hub the Owner put: an origin row stands for its hash. The hub
/// and the hash.
pub fn package_from_a_hub(v: &mut proofs_host::Vault, held: &shelf::Held, hub_name: &str, text: &str) -> (Id, String) {
    let files = vec![PackageFile { path: "SKILL.md".into(), content: text.as_bytes().to_vec() }];
    let hash = pack_hubs::package_tree::tree_hash(files.iter().map(|file| (file.path.as_str(), file.content.as_slice()))).expect("a tree");
    held.lock().expect("the shelf").insert(REF.into(), files);
    let put = HubPut { name: hub_name.into(), kind: HubKind::HttpIndex, endpoint: format!("https://{}.example/", hub_name.to_lowercase().replace(' ', "-")), trust: HubTrust::Community, filler: Some(shelf::PACK) };
    let hub = v.owner::<_, HubDone>(pack_hubs::verbs::PUT, &put, home()).hub;
    let set = RefSet { hub, ref_string: REF.into(), pin: HubPin::ContentHash(hash.clone()), policy: HubSyncPolicy::ContentHashFrozen, take_updates: false, kind: Name::new("skills.skill"), taker: Name::new("skills") };
    v.owner::<_, HubDone>(pack_hubs::verbs::REF_SET, &set, home());
    let _: PackageDone = v.owner(pack_hubs::verbs::FETCH, &RefArgs { hub, ref_string: REF.into() }, home());
    (hub, hash)
}

/// `who` files an issue about `subject` with the real self-heal pack, at the home world.
pub fn report(v: &mut proofs_host::Vault, who: Option<KeyHandle>, subject: &str, note: &str) -> Id {
    let args = ReportArgs { category: IssueCategory::Tool, subject: subject.into(), note: note.into(), fix: Some(ProposedFix { problem: PROBLEM.into(), fix: FIX.into() }), refs: Vec::new(), follows: None };
    v.done_by::<_, Reported>(who, pack_self_heal::verbs::REPORT, &args, home()).issue
}

/// The Owner keeps the maker's token with the core's own verb, bound to the maker at the code host for the
/// three verbs that send, and binds the maker's address at the home world.
pub fn bind_maker(v: &mut proofs_host::Vault, maker: Id) {
    let bindings = [verbs::SEND, verbs::RETRY, verbs::INTERVIEW_SETTLE].map(|purpose| Binding { account: maker, destination: Destination { host: CODE_HOST.into(), subdomains: false }, purpose }).to_vec();
    let kept: PutDone = v.owner(Name::new("secret.put"), &PutArgs { bindings, placement: Placement::BearerHeader, paid: false, value: TOKEN.to_vec() }, core_vault::log::log_place());
    let bound: MakerMoved = v.owner(verbs::MAKER_BIND, &MakerBind { maker, host: CODE_HOST.into(), path: ISSUES_PATH.into(), login: Some(kept.secret.0), encrypted: true }, home());
    assert!(bound.bound);
}

impl Vault {
    /// A rooted vault with tasks, self-heal, hubs, the shelf and the pack installed by the core's verb and one
    /// tick each: no step by hand. The Owner's own row lets reversible work go with no ask.
    pub fn installed() -> Vault {
        Vault::installed_beside(Build::default(), &[])
    }

    /// The same vault with the REAL pack `model-routing` and a recogniser behind its slot: the tag slot's role is
    /// bound, at the home world, to an offer that is not paid.
    pub fn installed_with_a_tagger() -> Vault {
        let build = Build::default().with_pack(pack_model_routing::declaration(), pack_model_routing::body()).with_pack(crate::tagger::declaration(), crate::tagger::body());
        let mut vault = Vault::installed_beside(build, &[pack_model_routing::declaration(), crate::tagger::declaration()]);
        crate::tagger::catalogue_at(&mut vault.vault, home());
        vault
    }

    fn installed_beside(others: Build, their_declarations: &[core_pack_api::Declaration]) -> Vault {
        let far = Arc::new(Mutex::new(Far::default()));
        let service = code_host(&far);
        let inbox = Service::start(inbox_routes());
        let held = shelf::Held::default();
        let (shelf_decl, shelf_body) = shelf::shelf(&held);
        let build = others
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(pack_self_heal::declaration(), pack_self_heal::body())
            .with_pack(pack_hubs::declaration(), pack_hubs::body())
            .with_pack(shelf_decl.clone(), shelf_body)
            .with_pack(declaration(), body())
            .reaching(CODE_HOST, &service)
            .reaching(INBOX_HOST, &inbox);
        let mut vault = proofs_host::Vault::open(build);
        for declaration in their_declarations.iter().cloned().chain([pack_tasks::declaration(), pack_self_heal::declaration(), pack_hubs::declaration(), shelf_decl, declaration()]) {
            vault.install(&declaration);
        }
        vault.never_ask_for_reversible_work();
        Vault { vault, service, inbox, far, held }
    }

    /// Closes the vault and opens its folders again; the code host's name leads to the service as before.
    pub fn reopen(&mut self) {
        self.vault.build = self.vault.build.clone().reaching(CODE_HOST, &self.service).reaching(INBOX_HOST, &self.inbox);
        self.vault.reopen();
    }

    /// The real hubs pack fetches a package from a hub the Owner put: an origin row stands for its hash. The hub
    /// and the hash.
    pub fn package_from_a_hub(&mut self, hub_name: &str, text: &str) -> (Id, String) {
        package_from_a_hub(&mut self.vault, &self.held, hub_name, text)
    }

    /// `who` files an issue about `subject` with the real self-heal pack, at the home world.
    pub fn report(&mut self, who: Option<KeyHandle>, subject: &str, note: &str) -> Id {
        report(&mut self.vault, who, subject, note)
    }

    /// The Owner keeps the maker's token with the core's own verb, bound to the maker at the code host for the
    /// three verbs that send, and binds the maker's address at the home world.
    pub fn bind_maker(&mut self, maker: Id) {
        bind_maker(&mut self.vault, maker)
    }

    /// The Owner binds the maker at its own inbox instead: a host no row of the request table names, with the
    /// maker's token bound to that host for the send.
    pub fn bind_maker_at_its_inbox(&mut self, maker: Id) {
        let bindings = vec![Binding { account: maker, destination: Destination { host: INBOX_HOST.into(), subdomains: false }, purpose: verbs::SEND }];
        let kept: PutDone = self.owner(Name::new("secret.put"), &PutArgs { bindings, placement: Placement::BearerHeader, paid: false, value: TOKEN.to_vec() }, core_vault::log::log_place());
        let bound: MakerMoved = self.owner(verbs::MAKER_BIND, &MakerBind { maker, host: INBOX_HOST.into(), path: INBOX_PATH.into(), login: Some(kept.secret.0), encrypted: true }, home());
        assert!(bound.bound);
    }

    /// A package from a hub, the maker bound, an issue about the package filed by `who`, and its preview by `who`.
    pub fn with_a_preview(&mut self, who: Option<KeyHandle>) -> Kept {
        self.with_a_preview_of(who, NOTE)
    }

    /// The same for an issue whose note is `note`.
    pub fn with_a_preview_of(&mut self, who: Option<KeyHandle>, note: &str) -> Kept {
        let (hub, hash) = self.package_from_a_hub("Quillfeather shelf", "# Heron ledger\nCount the herons.\n");
        let maker = maker_of_hub(hub);
        self.bind_maker(maker);
        let issue = self.report(who, &hash, note);
        let previewed: Previewed = self.done_by(who, verbs::PREVIEW, &PreviewArgs { issue, category: "bug".into() }, home());
        Kept { issue, maker, previewed }
    }

    /// A second person let in by the Owner and given the role of an Admin at the home world: what she may do
    /// with the pack is the pack's own preset for that role.
    pub fn let_in_an_admin(&mut self, label: &str) -> proofs_host::LetIn {
        let admin = self.let_in(label, None);
        self.give(core_pack_api::decls::grant::Holder::person(admin.person), Some(core_pack_api::decls::grant::roles::ADMIN), &[], core_grant::Reach::At(home()));
        admin
    }

    /// The Owner puts words at the front of an issue's note with the core's own verb `memory.edit_document`.
    pub fn change_the_note(&mut self, issue: Id, insert: &str) {
        use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput};
        use core_pack_api::rows::memory::{EntityId, Source};
        let edit = EditDocumentInput { entity: EntityId(issue), offset: 0, remove: 0, insert: insert.into(), source: Source::UserStated, written_from: Vec::new() };
        let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&edit).expect("plain data"), ..ActInput::default() };
        done(self.owner_frame(EDIT_DOCUMENT, frame, home()), &EDIT_DOCUMENT);
    }

    pub fn read_bundle(&mut self, who: Option<KeyHandle>, bundle: Id) -> BundleSeen {
        self.done_by(who, verbs::BUNDLE_READ, &BundleRef { bundle }, home())
    }

    /// The frame of a send of `bundle` that names `digest`: the one recipient is the maker's bound address, and
    /// the call names the record its request is made from.
    pub fn send_frame<T: serde::Serialize>(args: &T, bundle: Id) -> ActInput {
        let to = Recipient { role: RecipientRole::To, address: format!("https://{CODE_HOST}{ISSUES_PATH}") };
        ActInput { args: postcard::to_allocvec(args).expect("plain data"), recipients: vec![to], binds: vec![bundle_record_key(bundle)], ..ActInput::default() }
    }

    /// The frame of a send as a careful caller makes it: it names every row the request is made from, the
    /// bundle's record and the issue `feedback.bundle.read` answers for it (a bundle that is not shown: its
    /// record alone).
    fn frame_of_a_send<T: serde::Serialize>(&mut self, args: &T, bundle: Id) -> ActInput {
        let mut frame = Vault::send_frame(args, bundle);
        if let CallAnswer::Done { output, .. } = self.owner_answer(verbs::BUNDLE_READ, &BundleRef { bundle }, home()) {
            frame.binds = pack_maker_feedback::rows_of_a_send(bundle, decode::<BundleSeen>(&output).issue);
        }
        frame
    }

    pub fn send(&mut self, who: Option<KeyHandle>, bundle: Id, digest: &str) -> CallAnswer {
        let frame = self.frame_of_a_send(&SendArgs { bundle, digest: digest.into() }, bundle);
        self.call(who, verbs::SEND, frame, home())
    }

    pub fn retry(&mut self, who: Option<KeyHandle>, bundle: Id, digest: &str, outcome_unknown: bool) -> CallAnswer {
        let frame = self.frame_of_a_send(&RetryArgs { bundle, digest: digest.into(), outcome_unknown }, bundle);
        self.call(who, verbs::RETRY, frame, home())
    }

    /// The frame of a call that sends the row at `key`: the one recipient, and the row named.
    pub fn frame_naming<T: serde::Serialize>(args: &T, key: core_pack_api::rows::store::RowKey) -> ActInput {
        let to = Recipient { role: RecipientRole::To, address: format!("https://{CODE_HOST}{ISSUES_PATH}") };
        ActInput { args: postcard::to_allocvec(args).expect("plain data"), recipients: vec![to], binds: vec![key], ..ActInput::default() }
    }

    /// The JSON of the `n`th issue the code host filed.
    pub fn filed(&self, n: usize) -> serde_json::Value {
        serde_json::from_slice(&self.far.lock().expect("the code host").filed[n]).expect("json")
    }

    pub fn state_of(&mut self, bundle: Id) -> DeliveryState {
        self.read_bundle(None, bundle).state
    }

    /// The requests the code host took for filing.
    pub fn sends_seen(&self) -> usize {
        self.service.seen().iter().filter(|seen| seen.method == "POST" && seen.path.starts_with(ISSUES_PATH)).count()
    }

    /// The bytes of the bundle inside the `n`th issue the code host filed: the fenced base64 of its body.
    pub fn filed_bytes(&self, n: usize) -> (String, Vec<u8>) {
        use base64::Engine;
        let body: serde_json::Value = serde_json::from_slice(&self.far.lock().expect("the code host").filed[n]).expect("json");
        let text = body["body"].as_str().expect("an issue body");
        let (encoding, rest) = text.split_once("\n```base64\n").expect("the fenced block");
        let encoded = rest.strip_suffix("\n```").expect("the fence closes");
        (encoding.to_string(), base64::engine::general_purpose::STANDARD.decode(encoded).expect("base64"))
    }
}
