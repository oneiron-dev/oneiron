// REWRITE of crates/oneiron-server/src/embedder/local/mod.rs and crates/oneiron-server/src/oneironer/mod.rs (the
// entry of the local models; brief section 3, REWRITE row; the design's part 4)
//! THE ORGAN'S ENTRIES, as values in and values out: what each verb of the pack decides, called by the node organ host
//! (`hosts/node/src/local_models/organ.rs`, `LocalInferenceBody` via `CompiledBody::call`) for `status`,
//! `serve_admits` (and text-generation translation/error helpers), `want`, `drop_row`, and `fetch_starts`.
//! Still pending on the host side: NEEDS[G81]: `want` arming the fetch job for its pin; NEEDS[G26]: the fetch's GET
//! and its answer; NEEDS[G67] and NEEDS[G3]: the files the organ holds by hash. The pin's digest is the core's
//! fingerprint of [`pin_stored_bytes`], handed in: hashing is one place.

use crate::forms::slot::{
    CallKind, Finish, InputUsage, ModelHere, OutputUsage, Part, Role, SlotAnswer,
    SlotRequest, Usage,
};
use crate::served_at_home::served;
use crate::declaration::WEIGHTS_SOURCE_HOST;
use crate::forms::{LicenceYes, ModelPin, WantAsked, WeightsNamed, WeightsRow, WeightsState, WeightsStatus};
use crate::slot_failure::{Unserved, may_serve, unserved_answer, wrong_request};
use std::borrow::Cow;
use std::num::NonZeroU64;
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
        return Err(wrong_request("local.request_unreadable"));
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

/// Both device encodings validate the same text parts and sampling limits.
/// Keep message boundaries until the caller chooses a plain or chat encoding.
pub(crate) struct TextPlan<'a> {
    pub lines: Vec<(Role, Cow<'a, str>)>,
    pub temperature: Option<f64>,
    pub top_k: Option<u32>,
    pub top_p: Option<f64>,
    pub max_tokens: u64,
    pub seed: Option<u64>,
}

impl TextPlan<'_> {
    pub fn text(&self) -> String {
        self.lines.iter().map(|(_, line)| line.as_ref()).collect::<Vec<_>>().join("\n")
    }
}

pub(crate) fn parameter<T: std::str::FromStr>(raw: Option<&String>, error: &str) -> Result<Option<T>, SlotAnswer> {
    raw.map(|value| value.parse()).transpose().map_err(|_| wrong_request(error))
}

pub(crate) fn text_plan(request: &SlotRequest) -> Result<TextPlan<'_>, SlotAnswer> {
    let unsupported = || unserved_answer(Unserved::KindNotTaken);
    if request.kind != CallKind::Generate {
        return Err(unsupported());
    }
    let mut lines = Vec::with_capacity(request.messages.len());
    for message in &request.messages {
        let mut line = Cow::Borrowed("");
        for part in &message.parts {
            let Part::Text { text, .. } = part else { return Err(unsupported()) };
            line += text.as_str();
        }
        lines.push((message.role, line));
    }
    let params = &request.params;
    let temperature = parameter::<f64>(params.get("temperature"), "local.invalid_temperature")?;
    if temperature.is_some_and(|v| !v.is_finite() || v < 0.0) {
        return Err(wrong_request("local.invalid_temperature"));
    }
    let top_k = parameter(params.get("top_k"), "local.invalid_top_k")?;
    let top_p = parameter::<f64>(params.get("top_p"), "local.invalid_top_p")?;
    if top_p.is_some_and(|v| !(v > 0.0 && v <= 1.0)) {
        return Err(wrong_request("local.invalid_top_p"));
    }
    // Explicit limits override the model default. The provider ceiling always applies.
    let explicit = params.get("max_tokens").or_else(|| params.get("max_output_tokens"));
    let max_tokens = parameter::<NonZeroU64>(explicit, "local.invalid_max_tokens")?
        .or_else(|| NonZeroU64::new(request.limits.max_output_tokens))
        .into_iter()
        .chain(NonZeroU64::new(request.limits.provider_max_output_tokens))
        .min()
        .map_or(DEFAULT_TEXT_MAX_TOKENS, NonZeroU64::get);
    let seed = parameter(params.get("seed"), "local.invalid_seed")?;
    Ok(TextPlan { lines, temperature, top_k, top_p, max_tokens, seed })
}

pub fn slot_request_to_text_generate(request: &SlotRequest) -> Result<TextGenerateAsk, SlotAnswer> {
    let plan = text_plan(request)?;
    Ok(TextGenerateAsk {
        text: plan.text(),
        temperature: plan.temperature.unwrap_or_default(),
        top_k: plan.top_k,
        top_p: plan.top_p,
        max_tokens: plan.max_tokens,
        seed: plan.seed,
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
    use crate::device_talk::{DeviceCall, InputEncoding};
    use crate::forms::slot::FailureClass;
    use crate::test_slot::{message, request, text};
    use crate::tests::failed;
    use crate::weights_pin::sha256_bytes;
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

    use WantOutcome::{LicenceShown, PinRefused, Taken};
    const NC: &str = "cc-by-nc-4.0";
    const CARD_NONCOMMERCIAL: &[u8] = b"---\nlicense: cc-by-nc-4.0\n---\n";

    fn with_card(req: &WantAsked, bytes: &[u8]) -> WantOutcome {
        want(req, Some(&card_of(&pin(), bytes)), &[], "k".into(), false)
    }

    #[test]
    fn only_a_yes_for_the_fetched_licence_is_kept() {
        let mut bad = asked(None);
        bad.pin.source.revision = "main".into();
        assert_eq!(with_card(&bad, CARD), PinRefused(PinRefusal::RevisionNotACommit));

        for typed in [NC, "mit", "apache-2.0"] {
            for (bytes, licence) in
                [(CARD_NONCOMMERCIAL, Some(NC)), (b"".as_slice(), None), (b"# no front matter\n", None)]
            {
                let named = licence.unwrap_or("none named");
                let mut req = asked(None);
                req.pin.licence.id = typed.into();
                for yes in [
                    None,
                    Some(LicenceYes { id: None }),
                    asked(Some("apache-2.0")).licence_yes,
                    asked(Some("mit")).licence_yes,
                    asked(Some("CC-BY-NC-4.0")).licence_yes,
                    asked(Some(NC)).licence_yes,
                ] {
                    req.licence_yes = yes;
                    let accepted = req.licence_yes.as_ref() == Some(&LicenceYes { id: licence.map(Into::into) });
                    match with_card(&req, bytes) {
                        Taken { row } if accepted => {
                            assert_eq!(row.licence_yes, req.licence_yes);
                            assert_eq!(row.state, WeightsState::Wanted);
                        }
                        LicenceShown { line } if !accepted => assert!(line.contains(named), "{line}"),
                        got => panic!("{typed} {named} {:?}: {got:?}", req.licence_yes),
                    }
                }
            }
        }
    }

    #[test]
    fn only_one_balanced_pair_of_quotes_leaves_a_permissive_id() {
        let apache = Some("apache-2.0");
        for (value, id) in [
            ("apache-2.0", apache),
            ("'apache-2.0'", apache),
            ("\"apache-2.0\"", apache),
            ("apache-2.0\"", Some("apache-2.0\"")),
            ("'\"apache-2.0\"'", Some("\"apache-2.0\"")),
            ("\"apache-2.0'", Some("\"apache-2.0'")),
            ("'apache-2.0", Some("'apache-2.0")),
            ("\"", Some("\"")),
            ("\"\"", None),
        ] {
            let card = format!("---\nlicense: {value}\n---\n");
            assert_eq!(card_licence(card.as_bytes()).as_deref(), id);
            for req in [asked(None), asked(apache)] {
                match with_card(&req, card.as_bytes()) {
                    Taken { row } if id == apache => assert_eq!(row.licence_yes, None),
                    LicenceShown { .. } if id != apache => {}
                    got => panic!("{value}: {got:?}"),
                }
            }
        }
    }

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
        let shaped: [fn(&mut RequestFrame); 7] = [
            |r| r.headers = vec![("range".into(), "bytes=0-3".into())],
            |r| {
                use core_pack_api::base::fingerprint::{Id, Purpose};
                let id = Id::of(Purpose::new("test.stand-in-login"), &[b"0001"]);
                let destination =
                    core_pack_api::decls::secret::Destination { host: WEIGHTS_SOURCE_HOST.into(), subdomains: false };
                r.login = Some(core_pack_api::LoginUse { login: id, account: id, destination });
            },
            |r| r.host = "127.0.0.1".into(),
            |r| r.method = "POST".into(),
            |r| r.body = CARD.to_vec(),
            |r| r.query = vec![("file".into(), "README.md".into())],
            |r| r.path = format!("{}/../README.md", r.path),
        ];
        for shape in shaped {
            let mut card = card_of(&pin(), CARD);
            shape(&mut card.request);
            assert_eq!(refused(Some(&card)), WantOutcome::PinRefused(PinRefusal::CardNotOfThePin));
        }
        assert_eq!(
            refused(None),
            WantOutcome::PinRefused(PinRefusal::CardNotFetched),
            "a yes with no card read is never taken"
        );
        for status in [206, 302, 500] {
            let mut not_the_card = card_of(&pin(), CARD);
            not_the_card.answer.status = status;
            assert_eq!(
                refused(Some(&not_the_card)),
                WantOutcome::PinRefused(PinRefusal::CardNotFetched),
                "{status}: not the whole card"
            );
        }
        let mut absent = card_of(&pin(), b"");
        absent.answer.status = 404;
        assert!(
            matches!(want(&asked(None), Some(&absent), &[], "k".into(), false), WantOutcome::LicenceShown { line } if line.contains("none named"))
        );
    }

    #[test]
    fn undo_rechecks_the_card_against_the_stored_licence_approval() {
        let req = asked(Some(NC));
        let Taken { row } = with_card(&req, CARD_NONCOMMERCIAL) else { panic!() };
        let undo = drop_row(Some(fetch_whole(&row).row())).unwrap();
        assert_eq!(undo, req);
        assert!(matches!(with_card(&undo, CARD_NONCOMMERCIAL), Taken { .. }));
        let changed = with_card(&undo, b"---\nlicense: gemma\n---\n");
        assert!(matches!(changed, LicenceShown { line } if line.contains("gemma")));
        let mut other = pin();
        other.source.revision = "b".repeat(40);
        let card = card_of(&other, CARD_NONCOMMERCIAL);
        let check = |read| want(&undo, read, &[], "k".into(), false);
        assert_eq!(check(Some(&card)), PinRefused(PinRefusal::CardNotOfThePin));
        assert_eq!(check(None), PinRefused(PinRefusal::CardNotFetched));
    }

    fn generate() -> SlotRequest {
        let mut req = request(CallKind::Generate, "local-a", "this-machine", "local");
        req.messages.push(message(Role::User, "moon"));
        req
    }

    #[test]
    fn text_round_trip_preserves_sampling_and_reports_local_usage() {
        let mut req = generate();
        req.params = [("temperature", "0.5"), ("top_k", "8"), ("top_p", "0.9"), ("max_tokens", "12"), ("seed", "42")]
            .map(|(k, v)| (k.into(), v.into()))
            .into();
        assert_eq!(
            slot_request_to_text_generate(&req).unwrap(),
            TextGenerateAsk {
                text: "moon".into(),
                temperature: 0.5,
                top_k: Some(8),
                top_p: Some(0.9),
                max_tokens: 12,
                seed: Some(42),
            }
        );
        let answer = text_generate_to_slot_answer(TextGenerateOutcome {
            text: "light".into(),
            finish: TextFinish::Length,
            prompt_tokens: 2,
            completion_tokens: 12,
        });
        let SlotAnswer::Served { parts, terminal } = answer else { panic!("{answer:?}") };
        assert_eq!(parts, [text("light")]);
        assert_eq!(terminal.finish, Finish::Length);
        assert_eq!(terminal.model_answered, None);
        assert_eq!(terminal.partial, None);
        let usage = terminal.usage.unwrap();
        assert_eq!((usage.input.total, usage.output.total), (2, 12));
    }

    #[test]
    fn invalid_sampling_fails_before_either_device_encoding() {
        for (key, raw, detail) in [
            ("max_tokens", "0", "max_tokens"),
            ("max_output_tokens", "-1", "max_tokens"),
            ("seed", "01.5", "seed"),
            ("top_p", "NaN", "top_p"),
            ("top_p", "0", "top_p"),
            ("temperature", "-1", "temperature"),
            ("top_k", "4294967296", "top_k"),
        ] {
            let mut req = generate();
            req.params.insert(key.into(), raw.into());
            let expected = failed(FailureClass::InvalidRequest, &format!("local.invalid_{detail}"));
            assert_eq!(slot_request_to_text_generate(&req).unwrap_err(), expected);
            for encoding in [InputEncoding::TextJson, InputEncoding::ChatJson] {
                assert_eq!(DeviceCall::of(&req, encoding).unwrap_err(), expected);
            }
        }
    }

    #[test]
    fn provider_caps_both_output_limit_spellings() {
        let mut req = generate();
        for (provider, caller, expected) in [(0, 0, 64), (256, 0, 256), (256, 512, 256), (256, 128, 128), (0, 128, 128)]
        {
            req.limits.max_output_tokens = caller;
            req.limits.provider_max_output_tokens = provider;
            assert_eq!(slot_request_to_text_generate(&req).unwrap().max_tokens, expected);
        }
        for key in ["max_tokens", "max_output_tokens"] {
            for (provider, given, expected) in [
                (0, 512, 512),
                (0, 1000, 1000),
                (256, 1000, 256),
                (256, 512, 256),
                (256, 256, 256),
                (256, 100, 100),
                (256, 64, 64),
            ] {
                req.limits.provider_max_output_tokens = provider;
                req.params.insert(key.into(), given.to_string());
                assert_eq!(slot_request_to_text_generate(&req).unwrap().max_tokens, expected);
            }
            req.params.remove(key);
        }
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
