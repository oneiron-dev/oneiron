//! The test filler of the port `esign.seal`: a pack that answers as a seal organ does, with no key and no PDF
//! reader. Shaped on the old seal port's answers (`EsignSealed` with the sealer's own verification, and
//! `EsignSealerError::Unavailable`, of the old store's `blob_artifact/esign/sealer.rs`): a sealed copy begins with
//! the frozen bytes, unchanged, and what the sealer adds is appended.
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, VerbDecl, Version};
use pack_e_sign::port;
use pack_e_sign::seal_port::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// What the appended part of a stand-in seal begins with.
pub const SEAL_MARK: &[u8] = b"\n%stand-in seal over ";

/// The byte after which the stand-in's "PDF" has one more page.
pub const PAGE_BREAK: u8 = 0x0c;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Every item is sealed at the level asked.
    Seals,
    /// The organ cannot work now: its answer is `Unable::Unavailable`.
    Unavailable,
    /// As the first real filler's names page says it answers while no organ runs: `seal` and `verify` answer
    /// `Unable::Retryable` with the code `seal.organ_not_here`, and `inspect` (a form with no `Unable`) is refused
    /// with the filler's own word.
    OrganNotHere,
    /// The sealer says it sealed and verified; the port's verify says `Passed` with the flag `self_verify_ok` false.
    SecondFlagFalse,
    /// The "sealed" bytes are the frozen bytes, unchanged, and every report passes.
    BytesUnchanged,
    /// The first seal asked is answered `Unable::Unavailable`; every later one seals.
    FailsOnce,
    /// The organ seals, and is gone for the first report asked after it: the try ends between the filler's answer
    /// and the commit.
    GoneAfterTheFirstSeal,
    /// The seal asked as the n-th (from 1) is answered `Unable::Fatal`; every other one seals.
    FatalOn(usize),
    /// The first seal asked is answered `Unable::Retryable` with a wait of its own, in milliseconds; then it seals.
    RetryAfter(u64),
}

/// What the filler was asked, counted on the filler's side: the seals, the reports, and each seal's operation id.
#[derive(Clone, Default)]
pub struct Calls {
    pub seals: Arc<AtomicUsize>,
    pub verifies: Arc<AtomicUsize>,
    pub operations: Arc<Mutex<Vec<String>>>,
}

impl Calls {
    pub fn seals(&self) -> usize {
        self.seals.load(Ordering::SeqCst)
    }

    pub fn operations(&self) -> Vec<String> {
        self.operations.lock().expect("no test panics while it holds the list").clone()
    }
}

pub struct StandSealer {
    declaration: Declaration,
    mode: Mode,
    pub calls: Calls,
}

fn name_under(pack: &str, last: &str) -> Name {
    Name::parse(&format!("{pack}.{last}")).expect("a name under the pack's own")
}

/// The declaration and the body of the filler `pack`: one read verb per operation it fills.
pub fn sealer(pack: &'static str, mode: Mode) -> (Declaration, StandSealer) {
    let mut d = Declaration::new(Name::new(pack), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let (seal, verify, inspect) = (name_under(pack, "seal"), name_under(pack, "verify"), name_under(pack, "inspect"));
    d.verbs = vec![
        VerbDecl::read(inspect.clone(), port::FORM_INSPECT_REQUEST, port::FORM_INSPECTED).filling(port::SEAL, port::INSPECT),
        VerbDecl::read(seal.clone(), port::FORM_SEAL_REQUEST, port::FORM_SEAL_ANSWER).filling(port::SEAL, port::SEAL_ITEM),
        VerbDecl::read(verify.clone(), port::FORM_VERIFY_REQUEST, port::FORM_VERIFY_ANSWER).filling(port::SEAL, port::VERIFY),
    ];
    d.ports_filled = vec![port::SEAL];
    d.grant_asked.powers = [seal, verify, inspect].into_iter().collect();
    d.words.error_words = vec![name_under(pack, "unreadable"), name_under(pack, "organ_not_here")];
    (d.clone(), StandSealer { declaration: d, mode, calls: Calls::default() })
}

fn verdict(passed: bool, achieved: SealProfile) -> Verdict {
    Verdict {
        verdict: if passed { SealVerdict::Passed } else { SealVerdict::Failed },
        reasons: if passed { Vec::new() } else { vec!["no_signature".to_string()] },
        achieved: passed.then_some(achieved),
        self_verify_ok: passed,
        report: b"{\"stand_in\":true}".to_vec(),
        active_content: ActiveContent::default(),
    }
}

impl CompiledBody for StandSealer {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let pack = self.declaration.name.as_str().to_string();
        let unreadable = || Refusal::new(name_under(&pack, "unreadable"), format!("the request of {name} does not read as the port's form"));
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let not_here = || Unable::Retryable { stage: "seal".to_string(), code: "seal.organ_not_here".to_string(), retry_after_ms: None };
        let output = if name == &name_under(&pack, "seal") {
            let asked: SealRequest = postcard::from_bytes(&request).map_err(|_| unreadable())?;
            let nth = self.calls.seals.fetch_add(1, Ordering::SeqCst) + 1;
            self.calls.operations.lock().expect("no test panics while it holds the list").push(asked.operation.to_hex());
            let answer = match self.mode {
                Mode::Unavailable => SealAnswer::Unable(Unable::Unavailable { retry_after_ms: None }),
                Mode::OrganNotHere => SealAnswer::Unable(not_here()),
                Mode::FailsOnce if nth == 1 => SealAnswer::Unable(Unable::Unavailable { retry_after_ms: None }),
                Mode::FatalOn(n) if nth == n => SealAnswer::Unable(Unable::Fatal { stage: "seal".to_string(), code: "stand-sealer.will_not_seal".to_string() }),
                Mode::RetryAfter(ms) if nth == 1 => SealAnswer::Unable(Unable::Retryable { stage: "seal".to_string(), code: "stand-sealer.busy".to_string(), retry_after_ms: Some(ms) }),
                Mode::BytesUnchanged => SealAnswer::Sealed(Sealed { bytes: asked.original.clone(), requested: asked.profile, achieved: asked.profile, degraded: Vec::new(), self_verify: verdict(true, asked.profile) }),
                _ => {
                    let mut bytes = asked.original.clone();
                    bytes.extend_from_slice(SEAL_MARK);
                    let images = asked.fields.iter().filter(|field| matches!(&field.value, SealValue::SignaturePng(png) if png.starts_with(b"\x89PNG"))).count();
                    bytes.extend_from_slice(format!("{} fields, {images} signature images, {} evidence lines, operation {}", asked.fields.len(), asked.evidence_lines.len(), asked.operation.to_hex()).as_bytes());
                    SealAnswer::Sealed(Sealed { bytes, requested: asked.profile, achieved: asked.profile, degraded: Vec::new(), self_verify: verdict(true, asked.profile) })
                }
            };
            postcard::to_allocvec(&answer).expect("plain data")
        } else if name == &name_under(&pack, "inspect") && self.mode == Mode::OrganNotHere {
            return Err(Refusal::new(name_under(&pack, "organ_not_here"), "no organ runs here: the pages are not read"));
        } else if self.mode == Mode::OrganNotHere {
            postcard::to_allocvec(&VerifyAnswer::Unable(not_here())).expect("plain data")
        } else if name == &name_under(&pack, "inspect") {
            // The stand-in's "PDF" has one page, and one more after each form feed; every page is A4, upright.
            let asked: InspectRequest = postcard::from_bytes(&request).map_err(|_| unreadable())?;
            let pages = 1 + asked.pdf.iter().filter(|byte| **byte == PAGE_BREAK).count();
            let inspected = Inspected { pages: vec![PageBox { width_millipoints: 595_276, height_millipoints: 841_890, rotation: 0 }; pages], active_content: ActiveContent::default() };
            postcard::to_allocvec(&inspected).expect("plain data")
        } else {
            let asked: VerifyRequest = postcard::from_bytes(&request).map_err(|_| unreadable())?;
            let nth = self.calls.verifies.fetch_add(1, Ordering::SeqCst) + 1;
            let sealed = asked.pdf.windows(SEAL_MARK.len()).any(|window| window == SEAL_MARK);
            let answer = match self.mode {
                Mode::GoneAfterTheFirstSeal if nth == 1 => VerifyAnswer::Unable(Unable::Unavailable { retry_after_ms: None }),
                Mode::SecondFlagFalse => VerifyAnswer::Verified(Verdict { self_verify_ok: false, ..verdict(true, SealProfile::BaselineB) }),
                Mode::BytesUnchanged => VerifyAnswer::Verified(verdict(true, SealProfile::BaselineB)),
                _ => VerifyAnswer::Verified(verdict(sealed, SealProfile::BaselineB)),
            };
            postcard::to_allocvec(&answer).expect("plain data")
        };
        Ok(Answer { output, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
