// REWRITE of crates/oneiron-server/src/embedder/local/mod.rs and crates/oneiron-server/src/oneironer/mod.rs (the
// entry of the local models; brief section 3, REWRITE row; the design's part 4)
//! THE ORGAN'S ENTRIES, as values in and values out: what each verb of the pack decides, called by the node organ host
//! (`hosts/node/src/local_models/organ.rs`, `LocalInferenceBody` via `CompiledBody::call`) for `status`,
//! `serve_admits` (and text-generation translation/error helpers), `want`, `drop_row`, and `fetch_starts`.
//! Still pending on the host side: NEEDS[G81]: `want` arming the fetch job for its pin; NEEDS[G26]: the fetch's GET
//! and its answer; NEEDS[G67] and NEEDS[G3]: the files the organ holds by hash. The pin's digest is the core's
//! fingerprint of [`pin_stored_bytes`], handed in: hashing is one place.

use crate::forms::slot::{
    CallKind, Failure, FailureClass, Finish, InputUsage, ModelHere, OutputUsage, Part, SlotAnswer,
    SlotRequest, Usage,
};
use crate::served_at_home::served;
use crate::slot_failure::Unserved;
use crate::declaration::WEIGHTS_SOURCE_HOST;
use crate::forms::{LicenceYes, ModelPin, WantAsked, WeightsNamed, WeightsRow, WeightsState, WeightsStatus};
use crate::slot_failure::{may_serve, unserved_answer};
use crate::weights_licence::{LicenceAnswer, admit_want, card_licence};
use crate::weights_pin::{PinRefusal, card_path, check_pin, fetch_path};
use crate::weights_state::{FetchRun, fetch_begins, next_file, want_again, wanted};
use core_pack_api::{FarAnswer, RequestFrame};

/// The stored form of a pin, the bytes the core fingerprints into the row's key.
pub fn pin_stored_bytes(pin: &ModelPin) -> Vec<u8> {
    postcard::to_allocvec(pin).expect("a pin encodes: plain data")
}

/// What `local.weights.want` decides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WantOutcome {
    /// Put this row and arm the fetch job for its key. Its undo, `local.weights.drop`, removes a row that holds no
    /// present weights: a new one, or one wanted or failed before.
    Taken { row: WeightsRow },
    /// The weights are present already: nothing is written and nothing armed, so there is nothing to undo.
    Unchanged(WeightsNamed),
    /// Answer `local.licence_shown` with this line: nothing written, nothing armed.
    LicenceShown { line: String },
    /// Answer `local.pin_refused`.
    PinRefused(PinRefusal),
}

fn named(row: &WeightsRow) -> WeightsNamed {
    WeightsNamed { pin_digest: row.pin_digest.clone(), state: row.state.clone() }
}

/// The model card as the want's body fetched it through `local.source.file`: the request it sent and the far side's
/// answer, as the port handed them back. The verb's input carries no card: a card is only what a fetch brought.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardFetched {
    pub request: RequestFrame,
    pub answer: FarAnswer,
}

/// The licence id the card of THIS pin declares, when `card` is the GET of `card_path(pin)` (the same repository and
/// commit as the weights) at the declared source host, with no query, header, body or login (a range would cut the
/// card's front matter). A 200 answer is the card's bytes; a 404 says the commit holds no card (it names none:
/// asked). Anything else is refused: no card, another pin's card, another host's bytes, or an answer that is not the
/// whole card (a part, a redirect, a failure).
fn card_of_the_pin(pin: &ModelPin, card: Option<&CardFetched>) -> Result<Option<String>, PinRefusal> {
    let CardFetched { request, answer } = card.ok_or(PinRefusal::CardNotFetched)?;
    let of_the_pin = card_path(pin).is_some_and(|path| request.path == path)
        && request.host == WEIGHTS_SOURCE_HOST
        && request.method == "GET"
        && request.query.is_empty()
        && request.headers.is_empty()
        && request.body.is_empty()
        && request.login.is_none();
    if !of_the_pin {
        return Err(PinRefusal::CardNotOfThePin);
    }
    match answer.status {
        200 => Ok(card_licence(&answer.body)),
        404 => Ok(None),
        _ => Err(PinRefusal::CardNotFetched),
    }
}

/// `local.weights.want`: the pin is checked; a row of its key must hold the same pin and no other pin of its model
/// may stand among `rows` (this machine's rows); present weights change nothing; the licence is the one the card of
/// THIS pin declares (`card`, the fetch of `weights_pin::card_path`; any other card, or none, is refused), its line
/// shown where a yes is needed, and a yes is honoured only when given to the id this card shows; then the row is put
/// Wanted with that yes (a failed one wanted again, a wanted one armed again) and the fetch armed.
pub fn want(asked: &WantAsked, card: Option<&CardFetched>, rows: &[WeightsRow], pin_digest: String, noncommercial_without_yes: bool) -> WantOutcome {
    if let Err(refusal) = check_pin(&asked.pin) {
        return WantOutcome::PinRefused(refusal);
    }
    let standing = rows.iter().find(|row| row.pin_digest == pin_digest);
    if standing.is_some_and(|row| row.pin != asked.pin) {
        return WantOutcome::PinRefused(PinRefusal::NotTheStandingPin);
    }
    if rows.iter().any(|row| row.pin.model == asked.pin.model && row.pin_digest != pin_digest) {
        return WantOutcome::PinRefused(PinRefusal::ModelPinnedOtherwise);
    }
    if let Some(row) = standing.filter(|row| row.state == WeightsState::Present) {
        return WantOutcome::Unchanged(named(row));
    }
    let card_id = match card_of_the_pin(&asked.pin, card) {
        Ok(id) => id,
        Err(refusal) => return WantOutcome::PinRefused(refusal),
    };
    let yes = asked.licence_yes.as_ref().is_some_and(|yes| yes.id == card_id);
    let licence_yes = match admit_want(&asked.pin.model, card_id.as_deref(), &asked.pin.licence, noncommercial_without_yes, yes) {
        LicenceAnswer::ShowFirst { line } => return WantOutcome::LicenceShown { line },
        LicenceAnswer::Taken { yes_given, .. } => yes_given.then_some(LicenceYes { id: card_id }),
    };
    let row = match standing.and_then(want_again) {
        Some(row) => WeightsRow { licence_yes, ..row },
        None => wanted(asked.pin.clone(), pin_digest, licence_yes),
    };
    WantOutcome::Taken { row }
}

/// One step of the fetch job: the file to GET next (its request path) or `Done`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchStep {
    Get { path: String, request_path: String },
    Done,
}

/// The fetch job's first step on a row: a new run, every file from the first.
pub fn fetch_starts(row: &WeightsRow) -> (FetchRun, FetchStep) {
    let row = fetch_begins(row);
    let step = fetch_next(&row);
    (row, step)
}

/// The next step of a run after a file was held (`weights_state::file_held`): the next pinned file, or Done (present
/// or failed: nothing more is asked). It reads a run, never a stored row: a stored `checked` list plans nothing.
pub fn fetch_next(row: &FetchRun) -> FetchStep {
    if matches!(row.state, WeightsState::Failed { .. }) {
        return FetchStep::Done;
    }
    match next_file(row).and_then(|file| fetch_path(&row.pin, &file.path).map(|request_path| (file.path.clone(), request_path))) {
        Some((path, request_path)) => FetchStep::Get { path, request_path },
        None => FetchStep::Done,
    }
}

/// `local.weights.drop`: the row to delete (its files are freed by the organ), or None when no row stands. The
/// answer is the want that brings it back, the input of drop's undo: the stored pin, and the yes stored with it, given
/// to the licence id its card showed. The undo's want reads the card of that pin again and takes the yes only while
/// the card shows that same id.
pub fn drop_row(standing: Option<&WeightsRow>) -> Option<WantAsked> {
    standing.map(|row| WantAsked { pin: row.pin.clone(), licence_yes: row.licence_yes.clone() })
}

/// `local.status`: every row of this machine, in key order.
pub fn status(rows: &[WeightsRow]) -> WeightsStatus {
    let mut rows: Vec<WeightsNamed> = rows.iter().map(named).collect();
    rows.sort_by(|a, b| a.pin_digest.cmp(&b.pin_digest));
    WeightsStatus { rows }
}

/// `serve`'s first half: the request read and judged servable here, or the failure that answers it. The request is
/// read as `SlotRequest`, the head of `SlotRequestOnRoute` (the route's name after it is not needed here), so a walk
/// that hands either is read alike. An unreadable request ends the call (`InvalidRequest`); nothing was done.
pub fn serve_admits(request: &[u8], here: &[ModelHere]) -> Result<SlotRequest, SlotAnswer> {
    let Ok((asked, _route_name)) = postcard::take_from_bytes::<SlotRequest>(request) else {
        let failure = Failure { class: FailureClass::InvalidRequest, retry_after_secs: None, resets_at: Vec::new(), spent: None, detail: "local.request_unreadable".into() };
        return Err(SlotAnswer::Failed(failure));
    };
    may_serve(&asked, here).map(|()| asked).map_err(unserved_answer)
}

/// Default max output tokens when neither `params` nor `limits` specifies a bound.
pub const DEFAULT_TEXT_MAX_TOKENS: u64 = 64;

/// A validated text-generation ask extracted from a `model.slot.serve` request.
#[derive(Clone, Debug, PartialEq)]
pub struct TextGenerateAsk {
    pub text: String,
    pub temperature: f64,
    pub top_k: Option<u32>,
    pub top_p: Option<f64>,
    pub max_tokens: u64,
    pub seed: Option<u64>,
}

/// Terminal finish reason of one text-generation draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFinish {
    Stop,
    Length,
}

/// Answer produced by one local text-generation draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextGenerateOutcome {
    pub text: String,
    pub finish: TextFinish,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}

fn invalid_param(detail: &str) -> SlotAnswer {
    SlotAnswer::Failed(Failure {
        class: FailureClass::InvalidRequest,
        retry_after_secs: None,
        resets_at: Vec::new(),
        spent: None,
        detail: detail.into(),
    })
}

/// Translate an admitted `SlotRequest` into a text-only generation ask for the local runtime.
pub fn slot_request_to_text_generate(request: &SlotRequest) -> Result<TextGenerateAsk, SlotAnswer> {
    if request.kind != CallKind::Generate {
        return Err(unserved_answer(Unserved::KindNotTaken));
    }
    let mut lines = Vec::with_capacity(request.messages.len());
    for message in &request.messages {
        let mut combined = String::new();
        for part in &message.parts {
            match part {
                Part::Text { text, .. } => combined.push_str(text),
                _ => return Err(unserved_answer(Unserved::KindNotTaken)),
            }
        }
        lines.push(combined);
    }
    let text = lines.join("\n");
    let temperature = match request.params.get("temperature") {
        Some(raw) => match raw.parse::<f64>() {
            Ok(v) if v.is_finite() && v >= 0.0 => v,
            _ => return Err(invalid_param("local.invalid_temperature")),
        },
        None => 0.0,
    };
    let top_k = match request.params.get("top_k") {
        Some(raw) => match raw.parse::<u32>() {
            Ok(v) => Some(v),
            Err(_) => return Err(invalid_param("local.invalid_top_k")),
        },
        None => None,
    };
    let top_p = match request.params.get("top_p") {
        Some(raw) => match raw.parse::<f64>() {
            Ok(v) if v.is_finite() && v > 0.0 && v <= 1.0 => Some(v),
            _ => return Err(invalid_param("local.invalid_top_p")),
        },
        None => None,
    };
    let provider_ceiling = std::num::NonZeroU64::new(request.limits.provider_max_output_tokens);
    let explicit_max = request
        .params
        .get("max_tokens")
        .or_else(|| request.params.get("max_output_tokens"));
    let max_tokens = match explicit_max {
        Some(raw) => match raw.parse::<u64>() {
            Ok(v) if v >= 1 => provider_ceiling.map_or(v, |cap| v.min(cap.get())),
            _ => return Err(invalid_param("local.invalid_max_tokens")),
        },
        None => {
            let model_limit = std::num::NonZeroU64::new(request.limits.max_output_tokens);
            match (model_limit, provider_ceiling) {
                (Some(lim), Some(prov)) => lim.get().min(prov.get()),
                (Some(lim), None) => lim.get(),
                (None, Some(prov)) => prov.get(),
                (None, None) => DEFAULT_TEXT_MAX_TOKENS,
            }
        }
    };
    let seed = match request.params.get("seed") {
        Some(raw) => match raw.parse::<u64>() {
            Ok(v) => Some(v),
            Err(_) => return Err(invalid_param("local.invalid_seed")),
        },
        None => None,
    };
    Ok(TextGenerateAsk {
        text,
        temperature,
        top_k,
        top_p,
        max_tokens,
        seed,
    })
}

/// Convert a local text-generation outcome into the no-payment `SlotAnswer::Served`.
pub fn text_generate_to_slot_answer(outcome: TextGenerateOutcome) -> SlotAnswer {
    let finish = match outcome.finish {
        TextFinish::Stop => Finish::Stop,
        TextFinish::Length => Finish::Length,
    };
    let usage = Usage {
        input: InputUsage {
            total: outcome.prompt_tokens,
            cache_read: 0,
            cache_write: 0,
        },
        output: OutputUsage {
            total: outcome.completion_tokens,
            text: outcome.completion_tokens,
            reasoning: 0,
        },
    };
    served(
        vec![Part::Text {
            text: outcome.text,
            signature: None,
        }],
        finish,
        Some(usage),
        None,
    )
}

/// Structured slot failure when a requested model file is absent on this machine.
pub fn missing_model_answer() -> SlotAnswer {
    unserved_answer(Unserved::NotHere)
}

/// Structured slot failure when a local model file fails digest verification.
pub fn hash_mismatch_answer() -> SlotAnswer {
    unserved_answer(Unserved::HashMismatch)
}

/// Structured slot failure when the local runtime is unavailable or not ready.
pub fn not_ready_answer() -> SlotAnswer {
    unserved_answer(Unserved::NotReady)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::slot::SlotRequestOnRoute;
    use crate::slot_failure::tests::request;
    use crate::declaration::WEIGHTS_SOURCE_HOST;
    use crate::forms::LicenceYes;
    use crate::weights_pin::{card_path, sha256_bytes};
    use core_pack_api::{FarAnswer, RequestFrame};
    use crate::weights_pin::tests::pin;
    use crate::weights_state::{FetchRun, file_held};
    use proptest::prelude::*;

    fn asked(yes: Option<&str>) -> WantAsked {
        WantAsked { pin: pin(), licence_yes: yes.map(|id| LicenceYes { id: Some(id.into()) }) }
    }

    /// The GET of `pin`'s model card at its commit, at the declared source host, answered 200 with `body`: what the
    /// want's body brings through `local.source.file`.
    fn card_of(pin: &ModelPin, body: &[u8]) -> CardFetched {
        let request = RequestFrame { host: WEIGHTS_SOURCE_HOST.into(), method: "GET".into(), path: card_path(pin).unwrap(), ..RequestFrame::default() };
        CardFetched { request, answer: FarAnswer { status: 200, body: body.to_vec(), headers: Vec::new() } }
    }

    /// The model card at the pinned commit, declaring a permissive licence.
    const CARD: &[u8] = b"---\nlicense: apache-2.0\n---\n# example-embed\n";

    /// Runs the fetch of `row` with the pinned bytes' digests (what the organ would hold), file by file.
    fn fetch_whole(row: &WeightsRow) -> FetchRun {
        let (mut row, mut step) = fetch_starts(row);
        while let FetchStep::Get { path, .. } = step {
            let file = row.pin.files.iter().find(|f| f.path == path).unwrap().clone();
            row = file_held(&row, &path, file.bytes, &sha256_bytes(&file.sha256).unwrap());
            step = fetch_next(&row);
        }
        row
    }

    #[test]
    fn want_checks_the_pin_then_the_licence_then_arms_the_fetch() {
        let mut bad = asked(None);
        bad.pin.source.revision = "main".into();
        assert_eq!(want(&bad, Some(&card_of(&pin(), CARD)), &[], "k".into(), false), WantOutcome::PinRefused(PinRefusal::RevisionNotACommit));
        let mut gated = asked(None);
        gated.pin.licence.id = "cc-by-nc-4.0".into();
        assert!(matches!(want(&gated, Some(&card_of(&gated.pin, CARD_NONCOMMERCIAL)), &[], "k".into(), false), WantOutcome::LicenceShown { line } if line.contains("cc-by-nc-4.0")));
        gated.licence_yes = Some(LicenceYes { id: Some("cc-by-nc-4.0".into()) });
        assert!(matches!(want(&gated, Some(&card_of(&gated.pin, CARD_NONCOMMERCIAL)), &[], "k".into(), false), WantOutcome::Taken { row } if row.licence_yes.is_some() && row.state == WeightsState::Wanted));
    }

    #[test]
    fn a_request_on_a_loopback_route_is_answered_and_handed_on() {
        let here = [ModelHere { model: "example-embed".into(), ready: true, kinds: vec![crate::forms::slot::CallKind::Embed] }];
        let on_route = SlotRequestOnRoute { request: request(crate::forms::slot::CallKind::Embed, "example-embed", Some("127.0.0.1")), route_name: "model.route.x".into() };
        let answer = serve_admits(&postcard::to_allocvec(&on_route).unwrap(), &here).unwrap_err();
        assert!(matches!(answer, SlotAnswer::Failed(Failure { class: FailureClass::RouteRefused, .. })));
        assert!(matches!(serve_admits(b"\xff\xff", &here), Err(SlotAnswer::Failed(Failure { class: FailureClass::InvalidRequest, .. }))));
    }

    #[test]
    fn a_stray_quote_on_the_cards_licence_is_asked_never_taken_as_permissive() {
        for card in [&b"---\nlicense: apache-2.0\"\n---\n"[..], b"---\nlicense: '\"apache-2.0\"'\n---\n"] {
            let outcome = want(&asked(None), Some(&card_of(&pin(), card)), &[], "k".into(), false);
            assert!(matches!(&outcome, WantOutcome::LicenceShown { .. }), "{outcome:?}");
        }
        for card in [&b"---\nlicense: apache-2.0\n---\n"[..], b"---\nlicense: 'apache-2.0'\n---\n", b"---\nlicense: \"apache-2.0\"\n---\n"] {
            let outcome = want(&asked(None), Some(&card_of(&pin(), card)), &[], "k".into(), false);
            assert!(matches!(&outcome, WantOutcome::Taken { row } if row.licence_yes.is_none()), "{outcome:?}");
        }
    }

    /// The model card at the pinned commit, declaring a non-commercial licence.
    const CARD_NONCOMMERCIAL: &[u8] = b"---\nlicense: cc-by-nc-4.0\n---\n# example-embed\n";

    #[test]
    fn the_licence_is_the_cards_at_the_pinned_commit_never_the_id_the_caller_typed() {
        let mut typed = asked(None);
        typed.pin.licence.id = "mit".into();
        assert!(matches!(want(&typed, Some(&card_of(&typed.pin, CARD_NONCOMMERCIAL)), &[], "k".into(), false), WantOutcome::LicenceShown { line } if line.contains("cc-by-nc-4.0")));
        assert!(matches!(want(&typed, Some(&card_of(&typed.pin, b"# a card with no front matter\n")), &[], "k".into(), false), WantOutcome::LicenceShown { line } if line.contains("none named")));
        typed.licence_yes = Some(LicenceYes { id: Some("cc-by-nc-4.0".into()) });
        assert!(matches!(want(&typed, Some(&card_of(&typed.pin, CARD_NONCOMMERCIAL)), &[], "k".into(), false), WantOutcome::Taken { row } if row.licence_yes.is_some()));
    }

    /// The card classed is the fetch of THIS pin's card: the GET of `card_path(pin)` (same repository, same commit)
    /// at the declared host, with no body and no login. Another repository's card, another commit's, bytes the caller
    /// shaped as another request, and a want with no card read are refused, even with a yes to the id they show.
    #[test]
    fn the_card_classed_is_only_the_fetch_of_this_pins_card_at_its_commit() {
        let wanted = asked(Some("apache-2.0"));
        let refused = |card: Option<&CardFetched>| want(&wanted, card, &[], "k".into(), false);
        let mut other_repo = pin();
        other_repo.source.repo = "example-org/other-embed".into();
        let mut other_commit = pin();
        other_commit.source.revision = "b".repeat(40);
        for other in [other_repo, other_commit] {
            assert_eq!(refused(Some(&card_of(&other, CARD))), WantOutcome::PinRefused(PinRefusal::CardNotOfThePin));
        }
        let shaped: [&dyn Fn(&mut RequestFrame); 7] = [
            &|r| r.headers = vec![("range".into(), "bytes=0-3".into())],
            &|r| {
                let id = core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("test.stand-in-login"), &[b"0001"]);
                let destination = core_pack_api::decls::secret::Destination { host: WEIGHTS_SOURCE_HOST.into(), subdomains: false };
                r.login = Some(core_pack_api::LoginUse { login: id, account: id, destination });
            },
            &|r| r.host = "127.0.0.1".into(),
            &|r| r.method = "POST".into(),
            &|r| r.body = CARD.to_vec(),
            &|r| r.query = vec![("file".into(), "README.md".into())],
            &|r| r.path = format!("{}/../README.md", r.path),
        ];
        for shape in shaped {
            let mut card = card_of(&pin(), CARD);
            shape(&mut card.request);
            assert_eq!(refused(Some(&card)), WantOutcome::PinRefused(PinRefusal::CardNotOfThePin));
        }
        assert_eq!(refused(None), WantOutcome::PinRefused(PinRefusal::CardNotFetched), "a yes with no card read is never taken");
        for status in [206, 302, 500] {
            let mut not_the_card = card_of(&pin(), CARD);
            not_the_card.answer.status = status;
            assert_eq!(refused(Some(&not_the_card)), WantOutcome::PinRefused(PinRefusal::CardNotFetched), "{status}: not the whole card");
        }
        let mut absent = card_of(&pin(), b"");
        absent.answer.status = 404;
        assert!(matches!(want(&asked(None), Some(&absent), &[], "k".into(), false), WantOutcome::LicenceShown { line } if line.contains("none named")));
    }

    /// A yes is given to the id a line showed: it takes only a want whose card shows that same id, and a card that
    /// shows another id (or none) is shown again. A card naming none is taken on a yes given to "none named" only.
    #[test]
    fn a_yes_is_honoured_only_for_the_id_the_card_shows() {
        let card = card_of(&pin(), CARD_NONCOMMERCIAL);
        for other in [Some("apache-2.0"), Some("CC-BY-NC-4.0"), None] {
            let wanted = WantAsked { pin: pin(), licence_yes: Some(LicenceYes { id: other.map(Into::into) }) };
            assert!(matches!(want(&wanted, Some(&card), &[], "k".into(), false), WantOutcome::LicenceShown { line } if line.contains("cc-by-nc-4.0")), "{other:?}");
        }
        let WantOutcome::Taken { row } = want(&asked(Some("cc-by-nc-4.0")), Some(&card), &[], "k".into(), false) else { panic!() };
        assert_eq!(row.licence_yes, Some(LicenceYes { id: Some("cc-by-nc-4.0".into()) }));
        let blank = card_of(&pin(), b"");
        assert!(matches!(want(&asked(Some("mit")), Some(&blank), &[], "k".into(), false), WantOutcome::LicenceShown { .. }));
        let to_none = WantAsked { pin: pin(), licence_yes: Some(LicenceYes { id: None }) };
        assert!(matches!(want(&to_none, Some(&blank), &[], "k".into(), false), WantOutcome::Taken { row } if row.licence_yes == to_none.licence_yes));
        let WantOutcome::Taken { row } = want(&asked(Some("apache-2.0")), Some(&card_of(&pin(), CARD)), &[], "k".into(), false) else { panic!() };
        assert_eq!(row.licence_yes, None, "a permissive card asks no yes, so none is stored");
    }

    /// Drop's answer carries the id its yes was given to; the undo's want is taken only while the card it reads,
    /// of the stored pin, shows that same id.
    #[test]
    fn a_drops_undo_is_taken_only_while_the_stored_pins_card_shows_the_id_said_yes_to() {
        let WantOutcome::Taken { row } = want(&asked(Some("cc-by-nc-4.0")), Some(&card_of(&pin(), CARD_NONCOMMERCIAL)), &[], "k".into(), false) else { panic!() };
        let undo = drop_row(Some(fetch_whole(&row).row())).unwrap();
        assert_eq!(undo, WantAsked { pin: pin(), licence_yes: Some(LicenceYes { id: Some("cc-by-nc-4.0".into()) }) });
        assert!(matches!(want(&undo, Some(&card_of(&pin(), CARD_NONCOMMERCIAL)), &[], "k".into(), false), WantOutcome::Taken { .. }));
        let conditional = card_of(&pin(), b"---\nlicense: gemma\n---\n");
        assert!(matches!(want(&undo, Some(&conditional), &[], "k".into(), false), WantOutcome::LicenceShown { line } if line.contains("gemma")));
        let mut other_commit = pin();
        other_commit.source.revision = "b".repeat(40);
        assert_eq!(want(&undo, Some(&card_of(&other_commit, CARD_NONCOMMERCIAL)), &[], "k".into(), false), WantOutcome::PinRefused(PinRefusal::CardNotOfThePin));
        assert_eq!(want(&undo, None, &[], "k".into(), false), WantOutcome::PinRefused(PinRefusal::CardNotFetched));
    }

    #[test]
    fn slot_request_translates_to_text_generate_and_back_to_served_at_home() {
        use crate::forms::slot::{Message, Role};
        let mut req = request(CallKind::Generate, "local-a", None);
        req.messages = vec![Message {
            role: Role::User,
            parts: vec![Part::Text {
                text: "moon".into(),
                signature: None,
            }],
        }];
        req.params.insert("temperature".into(), "0.5".into());
        req.params.insert("top_k".into(), "8".into());
        req.params.insert("top_p".into(), "0.9".into());
        req.params.insert("max_tokens".into(), "12".into());
        req.params.insert("seed".into(), "42".into());

        let ask = slot_request_to_text_generate(&req).expect("valid generate request");
        assert_eq!(ask.text, "moon");
        assert_eq!(ask.temperature, 0.5);
        assert_eq!(ask.top_k, Some(8));
        assert_eq!(ask.top_p, Some(0.9));
        assert_eq!(ask.max_tokens, 12);
        assert_eq!(ask.seed, Some(42));

        let ans = text_generate_to_slot_answer(TextGenerateOutcome {
            text: "light".into(),
            finish: TextFinish::Length,
            prompt_tokens: 2,
            completion_tokens: 12,
        });
        match ans {
            SlotAnswer::Served { parts, terminal } => {
                assert_eq!(
                    parts,
                    vec![Part::Text {
                        text: "light".into(),
                        signature: None,
                    }]
                );
                assert_eq!(terminal.finish, Finish::Length);
                assert_eq!(terminal.model_answered, None);
                assert_eq!(terminal.partial, None);
                let usage = terminal.usage.expect("usage recorded");
                assert_eq!(usage.input.total, 2);
                assert_eq!(usage.output.total, 12);
            }
            other => panic!("expected served answer, got {other:?}"),
        }

        let mut bad = req.clone();
        bad.params.insert("max_tokens".into(), "0".into());
        assert!(matches!(
            slot_request_to_text_generate(&bad),
            Err(SlotAnswer::Failed(Failure {
                class: FailureClass::InvalidRequest,
                ..
            }))
        ));

        let missing = missing_model_answer();
        assert!(matches!(
            missing,
            SlotAnswer::Failed(Failure {
                class: FailureClass::NotSent,
                detail,
                ..
            }) if detail == "local.not_ready"
        ));
    }

    #[test]
    fn explicit_max_tokens_is_capped_by_nonzero_provider_ceiling() {
        use crate::forms::slot::{Message, Role};
        let mut req = request(CallKind::Generate, "local-a", None);
        req.messages = vec![Message {
            role: Role::User,
            parts: vec![Part::Text {
                text: "moon".into(),
                signature: None,
            }],
        }];
        req.limits.provider_max_output_tokens = 256;

        req.params.insert("max_tokens".into(), "1000".into());
        assert_eq!(slot_request_to_text_generate(&req).unwrap().max_tokens, 256);
        req.params.insert("max_tokens".into(), "256".into());
        assert_eq!(slot_request_to_text_generate(&req).unwrap().max_tokens, 256);
        req.params.insert("max_tokens".into(), "100".into());
        assert_eq!(slot_request_to_text_generate(&req).unwrap().max_tokens, 100);

        req.params.remove("max_tokens");
        req.params.insert("max_output_tokens".into(), "512".into());
        assert_eq!(slot_request_to_text_generate(&req).unwrap().max_tokens, 256);
        req.params.insert("max_output_tokens".into(), "64".into());
        assert_eq!(slot_request_to_text_generate(&req).unwrap().max_tokens, 64);

        req.limits.provider_max_output_tokens = 0;
        req.params.insert("max_output_tokens".into(), "512".into());
        assert_eq!(slot_request_to_text_generate(&req).unwrap().max_tokens, 512);
        req.params.remove("max_output_tokens");
        req.params.insert("max_tokens".into(), "1000".into());
        assert_eq!(
            slot_request_to_text_generate(&req).unwrap().max_tokens,
            1000
        );

        req.params.clear();
        req.limits.max_output_tokens = 0;
        req.limits.provider_max_output_tokens = 0;
        assert_eq!(
            slot_request_to_text_generate(&req).unwrap().max_tokens,
            DEFAULT_TEXT_MAX_TOKENS
        );
        req.limits.provider_max_output_tokens = 256;
        assert_eq!(slot_request_to_text_generate(&req).unwrap().max_tokens, 256);
        req.limits.max_output_tokens = 512;
        assert_eq!(slot_request_to_text_generate(&req).unwrap().max_tokens, 256);
        req.limits.max_output_tokens = 128;
        assert_eq!(slot_request_to_text_generate(&req).unwrap().max_tokens, 128);
        req.limits.provider_max_output_tokens = 0;
        assert_eq!(slot_request_to_text_generate(&req).unwrap().max_tokens, 128);
    }

    proptest! {
        /// Data with no copy: a drop and a want and one fetch bring the same key and the same hashes back.
        #[test]
        fn a_drop_then_a_want_and_one_fetch_bring_the_same_hashes_back(digest_seed: u8) {
            let key = format!("{digest_seed:02x}");
            let WantOutcome::Taken { row } = want(&asked(None), Some(&card_of(&pin(), CARD)), &[], key.clone(), false) else { panic!() };
            let present = fetch_whole(&row);
            let undo = drop_row(Some(present.row())).unwrap();
            prop_assert_eq!(&undo.pin, &present.pin);
            let WantOutcome::Taken { row: again } = want(&undo, Some(&card_of(&undo.pin, CARD)), &[], key.clone(), false) else { panic!() };
            let back = fetch_whole(&again);
            prop_assert_eq!(&back.pin, &present.pin);
            prop_assert_eq!(&back.checked, &present.checked);
            prop_assert_eq!(&back.pin_digest, &key);
            prop_assert_eq!(pin_stored_bytes(&back.pin), pin_stored_bytes(&present.pin));
        }

        /// A wrong byte in any one file ends the run failed at that file, and nothing more is asked.
        #[test]
        fn a_wrong_byte_anywhere_ends_failed_and_asks_nothing_more(wrong in 0usize..2, flip in 0usize..32) {
            let WantOutcome::Taken { row } = want(&asked(None), Some(&card_of(&pin(), CARD)), &[], "k".into(), false) else { panic!() };
            let (mut row, mut step) = fetch_starts(&row);
            let mut index = 0;
            while let FetchStep::Get { path, .. } = step {
                let file = row.pin.files[index].clone();
                let mut digest = sha256_bytes(&file.sha256).unwrap();
                if index == wrong { digest[flip] ^= 1; }
                row = file_held(&row, &path, file.bytes, &digest);
                step = fetch_next(&row);
                index += 1;
            }
            let failed_file = row.pin.files[wrong].path.clone();
            prop_assert_eq!(row.state.clone(), WeightsState::Failed { word: "local.hash_mismatch".into(), file: Some(failed_file) });
            prop_assert_eq!(index, wrong + 1);
        }
    }
}
