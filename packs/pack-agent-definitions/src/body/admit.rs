//! `agentdef.admit`: a person's own act makes ONE agent from one saved version, by the core's
//! `pack.admit_agent_of_act` (need ADEF-NEW-6, landed). The body holds no key: the Gate signs the admission and the
//! Grant with the key of the person whose act it is, never for a job, an entry that hears or another pack's body.
//! The agent is named by its definition, its digest is the version's: each version is admitted once.

use super::{AgentDefinitionsBody, encoded, form_key, state_key, state_to_write, version_key};
use crate::forms::{AdmitArgs, Admitted, DefinitionWithEntries, MadeAs, MadeSeen, VersionRef};
use crate::{PACK, kinds, receipt_words, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::people::PersonId;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ADMIT_AGENT_OF_ACT, ActContext, ActInput, AdmitOfActArgs, Answer, ContentHash, CoreCalls, GrantAsked, InnerCall};

impl AgentDefinitionsBody {
    /// Reads the version's digest, label and bound, asks the core to admit the one agent with the bound's verbs as
    /// its Grant (the core refuses a power the caller does not hold at the vault, before any ask), and writes the
    /// `made` row that names the version and the giver. A second admit of the same version is the core's
    /// `pack.agent_admitted_already` and writes nothing.
    /// After a hold the core's outcome of the admission is asked FIRST: an admission the core applied (its answer at
    /// hand or not) gets its `made` row though the definition was set off since, and the answer says so; only an
    /// admission not yet applied is refused by the state. A retired definition is refused `agentdef.retired` before
    /// its version is read: retire archives every version and the act's view shows none, so the request cannot be
    /// made again to ask its outcome (an admission applied before a retire gets no row: need ADMIT-RETIRED-OUTCOME).
    pub(super) fn admit(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: AdmitArgs) -> Result<Answer, Refusal> {
        let (state, _) = state_to_write(view, cx, &args.definition)?;
        if state.retired {
            return Err(Refusal::new(words::RETIRED, "the definition is retired: nothing new is made from it"));
        }
        let stopped = (!state.on).then_some(words::OFF);
        let from = VersionRef { definition: args.definition, version: args.version };
        let (definition, _) = self.version_of(view, cx, core.memory(), &from)?;
        let asked = admission_of(&from, &definition)?;
        // The rows the request is made from, named so the yes of a held admission covers them at the revision shown.
        let binds = vec![state_key(&args.definition), version_key(&from), form_key(&from)];
        let input = ActInput { args: encoded(&asked), binds, ..ActInput::default() }.encode();
        let call = match core.inner_outcome(&ADMIT_AGENT_OF_ACT, &input) {
            Some(started @ (InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) | InnerCall::Held(_))) => started,
            Some(InnerCall::Refused(_)) | None => match stopped {
                Some(word) => return Err(Refusal::new(word, "the definition is off: nothing is made from it until it is switched on (agentdef.set_on)")),
                None => core.call_verb(&ADMIT_AGENT_OF_ACT, &input),
            },
        };
        let agent: PersonId = match call {
            InnerCall::Done(output) => postcard::from_bytes(&output).map_err(|_| Refusal::new(words::STORED_UNREADABLE, "the core's admission did not answer a person"))?,
            // Applied, its answer not at hand: the core names the agent by the pack, its name and the digest.
            InnerCall::DoneNotAtHand(_) => admitted_agent_id(&asked),
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::Refused(refusal) => return Err(refusal),
        };
        let made = MadeSeen { from, made: agent.0, made_as: MadeAs::Resident, by: cx.actor.id, at: cx.at };
        let row = Draft::in_form(made_key(&args.definition, &agent.0), kinds::MADE, cx.place, &made)
            .map_err(|_| Refusal::new(words::STORED_UNREADABLE, "a row of the pack does not encode in its stored form"))?;
        let out = Admitted { agent: agent.0, from, digest: asked.digest, definition_stopped: stopped };
        Ok(Answer { output: encoded(&out), batch: Batch::new().put(row), ..Answer::default() }.ending_in(receipt_words::ADMITTED))
    }
}

/// What the core is asked to admit: the agent named by its definition under the pack's name, the digest of the whole
/// saved version (the labels of its models in it; a list of ids alone keeps the digest it always had), the version's
/// name as its label, and the bound's verbs as its Grant. The core gives that Grant at
/// the whole vault: a bound that names places, or that keeps writes as proposals, is narrower than what the core can
/// give, so it is refused rather than widened (needs ADEF-NEW-7 and G31).
pub(crate) fn admission_of(from: &VersionRef, definition: &DefinitionWithEntries) -> Result<AdmitOfActArgs, Refusal> {
    if !definition.bound.places.is_empty() || definition.bound.propose_only {
        return Err(Refusal::new(
            words::NOT_BUILT,
            "the core gives an admitted agent its Grant at the whole vault, with every write landing: a bound that names places (ADEF-NEW-7) or keeps writes as proposals (G31) would be widened, so it is not admitted",
        ));
    }
    let agent = agent_name(&from.definition);
    let digest = ContentHash::of(&encoded(definition));
    Ok(AdmitOfActArgs { agent, digest, label: definition.name.clone(), grant: GrantAsked { powers: definition.bound.verbs.iter().cloned().collect() } })
}

/// The agent made from a definition, under the pack's own name: one name per definition, one agent per version's digest.
pub fn agent_name(definition: &Id) -> Name {
    Name::parse(&format!("{PACK}.def_{}", definition.to_hex())).expect("a pack name, a dot and hex digits make a name")
}

/// The id the core gives the agent it admits for `asked` (`pack.admit_agent_of_act`): made of the pack's name, the
/// agent's name and the version's digest, so the `made` row of an admission whose answer is not at hand names it.
pub fn admitted_agent_id(asked: &AdmitOfActArgs) -> PersonId {
    PersonId::of(&[PACK.as_str().as_bytes(), asked.agent.as_str().as_bytes(), &asked.digest.0])
}

/// The key of a `made` row: the definition's id first (`made_from` reads by it), then the agent's.
pub(super) fn made_key(definition: &Id, agent: &Id) -> RowKey {
    let mut key = definition.to_stored().to_vec();
    key.extend_from_slice(&agent.to_stored());
    RowKey::new(kinds::MADE, key)
}
