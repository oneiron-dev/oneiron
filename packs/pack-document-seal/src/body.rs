//! The body: the identity rows, and the port's entries. A PDF is read only in the organ, a process of its own; the
//! organ form is a name and no call (needs G32, G72), so on every machine today a member that would read a PDF
//! answers `seal.organ_not_here` and no PDF is parsed.
use crate::declaration::declaration;
use crate::forms::{Identities, IdentityReadArgs, IdentityRow, IdentitySetArgs, IdentityWritten, PdfArgs};
use crate::seal_port::{CleanRequest, InspectRequest, RenewRequest, SealAnswer, SealRequest, Unable, VerifyAnswer, VerifyRequest};
use crate::{PACK, keys, kinds, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct SealBody {
    declaration: Declaration,
}

pub fn body() -> SealBody {
    SealBody { declaration: declaration() }
}

fn refusal(word: Name, detail: impl Into<String>) -> Refusal {
    Refusal::new(word, detail.into())
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

/// The key of an identity's row: its name, under the table's.
pub fn identity_key(name: &str) -> RowKey {
    RowKey::new(kinds::IDENTITY, name.as_bytes().to_vec())
}

/// The identities that hold at `cx`'s place: rows at that place or at a place around it. A row elsewhere is not
/// there for this act.
fn identities_here(cx: &ActContext, view: &dyn View) -> Vec<IdentityRow> {
    view.scan(&kinds::IDENTITY, &[]).into_iter().filter(|(_, row)| cx.place.is_inside(&row.place)).filter_map(|(_, row)| row.read_in_form::<IdentityRow>().ok()).collect()
}

/// The identity `seal.identity.default` names, when it is set and its row holds here.
// CHOICE[SEAL-4]: no identity is generated: with none the answer is `seal.no_identity`.
fn default_identity(cx: &ActContext, view: &dyn View) -> Result<IdentityRow, Refusal> {
    let named = cx.settings.get(&keys::IDENTITY_DEFAULT).and_then(|value| value.as_text()).unwrap_or_default().to_string();
    if named.is_empty() {
        return Err(refusal(words::NO_IDENTITY, format!("no sealing identity: the Setting {} names none", keys::IDENTITY_DEFAULT)));
    }
    identities_here(cx, view).into_iter().find(|identity| identity.name == named).ok_or_else(|| refusal(words::NO_IDENTITY, format!("the identity the Setting {} names is not here", keys::IDENTITY_DEFAULT)))
}

/// What every member that reads a PDF answers while no organ runs on this machine (G32, G72).
fn organ_not_here(what: &Name) -> Refusal {
    refusal(words::ORGAN_NOT_HERE, format!("{what}: no seal organ runs on this machine; no PDF was read"))
}

/// A refusal carried in the port's own form: the word as the filler's code, tried again by the caller's work.
fn unable(refused: Refusal) -> Unable {
    Unable::Retryable { stage: PACK.as_str().to_string(), code: refused.word.as_str().to_string(), retry_after_ms: None }
}

impl SealBody {
    fn args<T: DeserializeOwned>(&self, name: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let verb = self.declaration.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| refusal(words::INPUT_REFUSED, format!("{name} is no verb of this pack")))?;
        let frame = read_input(verb, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| refusal(words::INPUT_REFUSED, format!("the input of {name} does not read as its form")))
    }

    fn identity_set(&self, cx: &ActContext, view: &dyn View, mut set: IdentitySetArgs) -> Result<Answer, Refusal> {
        if set.name.is_empty() || set.chain.is_empty() {
            return Err(refusal(words::INPUT_REFUSED, "an identity names itself and carries its signer's certificate"));
        }
        if set.anchors.is_empty() {
            // Old seal_worker.rs: with no anchor set, the chain's last certificate, or the signer's own.
            set.anchors = set.chain.last().cloned().into_iter().collect();
        }
        // NOT BUILT: the check that the chain's first certificate matches the key Secret holds asks Secret for the
        // key's public part (need G5); until then the set is refused by nothing here.
        // An identity stays so that the seals made with it verify (brief section 2): a name that stands is refused and
        // nothing is replaced; a new key or algorithm is an identity of a new name; which one seals is the risky
        // Setting's alone. The old code read its one identity from files and retired none: no verb deletes one.
        let key = identity_key(&set.name);
        if view.get(&key).is_some() {
            return Err(refusal(words::IDENTITY_EXISTS, format!("the identity {} stands and is never replaced: set a new key under a new name", set.name)));
        }
        let draft = Draft::in_form(key.clone(), kinds::IDENTITY, cx.place, &set).map_err(|_| refusal(words::INPUT_REFUSED, "the identity does not write as its form"))?;
        let written = IdentityWritten { name: set.name };
        Ok(Answer { output: encode(&written), batch: Batch::new().expect(key, Expected::Absent).put(draft), ..Answer::default() })
    }
}

impl CompiledBody for SealBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let output = if name == &verbs::VERIFY || name == &verbs::INSPECT {
            let _: PdfArgs = self.args(name, cx, input)?;
            return Err(organ_not_here(name));
        } else if name == &verbs::IDENTITY_READ {
            let _: IdentityReadArgs = self.args(name, cx, input)?;
            encode(&Identities { identities: identities_here(cx, view) })
        } else if name == &verbs::IDENTITY_SET {
            let set: IdentitySetArgs = self.args(name, cx, input)?;
            return self.identity_set(cx, view, set);
        } else if name == &verbs::ENTRY_SEAL {
            let _: SealRequest = self.args(name, cx, input)?;
            // The identity first: with none, nothing else is asked and no PDF is read.
            let refused = default_identity(cx, view).err().unwrap_or_else(|| organ_not_here(name));
            encode(&SealAnswer::Unable(unable(refused)))
        } else if name == &verbs::ENTRY_RENEW {
            let _: RenewRequest = self.args(name, cx, input)?;
            encode(&SealAnswer::Unable(unable(organ_not_here(name))))
        } else if name == &verbs::ENTRY_VERIFY {
            let _: VerifyRequest = self.args(name, cx, input)?;
            encode(&VerifyAnswer::Unable(unable(organ_not_here(name))))
        } else if name == &verbs::ENTRY_INSPECT {
            let _: InspectRequest = self.args(name, cx, input)?;
            return Err(organ_not_here(name));
        } else if name == &verbs::ENTRY_CLEAN {
            let _: CleanRequest = self.args(name, cx, input)?;
            return Err(organ_not_here(name));
        } else {
            return Err(refusal(words::INPUT_REFUSED, format!("{name} is no verb of this pack")));
        };
        Ok(Answer { output, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
