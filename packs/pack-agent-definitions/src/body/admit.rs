//! `agentdef.admit`: a person's own act makes ONE agent from one saved version, by the core's
//! `pack.admit_agent_of_act` (need ADEF-NEW-6, landed). The body holds no key: the Gate signs the admission and the
//! Grant with the key of the person whose act it is, never for a job, an entry that hears or another pack's body.
//! The agent is named by its definition, its digest is the version's: each version is admitted once.

use super::document::{Exact, is_in};
use super::projection::Fit;
use super::read::{Link, Reads};
use super::resolve::content_of;
use super::{
    AgentDefinitionsBody, MadeRow, answering, drafted, encoded, form_key, legacy, state_key,
    version_key,
};
use crate::forms::{AdmitArgs, Admitted, DefinitionWithEntries, MadeAs, VersionRef};
use crate::{PACK, kinds, receipt_words, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::people::PersonId;
use core_pack_api::rows::store::{Batch, RowKey};
use core_pack_api::{
    ADMIT_AGENT_OF_ACT, ActInput, AdmitOfActArgs, Answer, ContentHash, CoreCalls, GrantAsked,
    InnerCall,
};

impl Reads<'_> {
    /// What stands under a label as an agent is made from it: whole, with every version it takes its words from.
    pub(super) fn to_make_from(
        &self,
        from: &VersionRef,
    ) -> Result<(Vec<Link>, DefinitionWithEntries), Refusal> {
        let chain = self.under_label(from, Fit::Whole)?;
        let fields = content_of(&chain, Fit::Whole)?.answered();
        Ok((chain, fields))
    }

    /// The row of a resident made from the last of `chain`: the exact versions, the saves they were and their digest
    /// stand in it, so what the agent was made from is never read off a label that has come to stand for more.
    pub(super) fn resident(
        &self,
        agent: Id,
        from: VersionRef,
        chain: &[Link],
        digest: ContentHash,
    ) -> Result<MadeRow, Refusal> {
        let chain: Vec<Exact> = chain.iter().map(|link| link.exact.clone()).collect();
        let mut saves = Vec::new();
        for Exact { version, cut } in &chain {
            let Some(cut) = cut else { continue };
            let stands = self.stands(&version.definition)?;
            let under = stands.under(version.version);
            saves.extend(
                under
                    .filter(|save| is_in(&save.cut, cut))
                    .map(|save| save.act),
            );
        }
        Ok(MadeRow {
            from,
            made: agent,
            made_as: MadeAs::Resident,
            by: self.cx.actor.id,
            at: self.cx.at,
            chain,
            digest: Some(digest),
            saves,
        })
    }
}

impl AgentDefinitionsBody {
    /// Reads the version's digest, label and bound, asks the core to admit the one agent with the bound's verbs as
    /// its Grant (the core refuses a power the caller does not hold at the vault, before any ask), and writes the
    /// `made` row that names the version and the giver. Beside the bound's Grant the core gives the agent the role
    /// `delegate`, the engine's resident agent role, at the admission's place, where the caller may give a role
    /// (good defaults B3, 28 Dec 2026): the agent toolkit of the packs' presets (Code Mode, the board, folds, notes,
    /// recall) is the default, and the bound only adds verbs to it. A second admit of the same version is the core's
    /// `pack.agent_admitted_already` and writes nothing.
    /// After a hold the core's outcome of the admission is asked FIRST: an admission the core applied (its answer at
    /// hand or not) gets its `made` row though the definition was set off since, and the answer says so; only an
    /// admission not yet applied is refused by the state. A retired definition is refused `agentdef.retired` before
    /// its version is read: retire archives every version and the act's view shows none, so the request cannot be
    /// made again to ask its outcome (an admission applied before a retire gets no row: need ADMIT-RETIRED-OUTCOME).
    pub(super) fn admit(
        &self,
        reads: Reads<'_>,
        core: &dyn CoreCalls,
        args: AdmitArgs,
    ) -> Result<Answer, Refusal> {
        let cx = reads.cx;
        let stands = reads.to_write(&args.definition)?;
        if stands.state.retired {
            return Err(Refusal::new(
                words::RETIRED,
                "the definition is retired: nothing new is made from it",
            ));
        }
        let stopped = (!stands.on()).then_some(words::OFF);
        let from = VersionRef {
            definition: args.definition,
            version: args.version,
        };
        let (chain, definition) = reads.to_make_from(&from)?;
        let asked = admission_of(&from, &definition)?;
        // The rows the request is made from, named so the yes of a held admission covers them at the revision shown.
        let binds = vec![
            state_key(&args.definition),
            version_key(&from),
            form_key(&from),
        ];
        let input = ActInput {
            args: encoded(&asked),
            binds,
            ..ActInput::default()
        }
        .encode();
        let call = match core.inner_outcome(&ADMIT_AGENT_OF_ACT, &input) {
            Some(
                started @ (InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) | InnerCall::Held(_)),
            ) => started,
            Some(InnerCall::Refused(_)) | None => match stopped {
                Some(word) => {
                    return Err(Refusal::new(
                        word,
                        "the definition is off: nothing is made from it until it is switched on (agentdef.set_on)",
                    ));
                }
                None => core.call_verb(&ADMIT_AGENT_OF_ACT, &input),
            },
        };
        let agent: PersonId = match call {
            InnerCall::Done(output) => postcard::from_bytes(&output).map_err(|_| {
                let why = "the core's admission did not answer a person";
                Refusal::new(words::STORED_UNREADABLE, why)
            })?,
            // Applied, its answer not at hand: the core names the agent by the pack, its name and the digest.
            InnerCall::DoneNotAtHand(_) => admitted_agent_id(&asked),
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::Refused(refusal) => return Err(refusal),
        };
        let made = reads.resident(agent.0, from, &chain, asked.digest)?;
        let key = made_key(&args.definition, &agent.0);
        let row = drafted(key, kinds::MADE, cx.place, &made)?;
        let out = Admitted {
            agent: agent.0,
            from,
            digest: asked.digest,
            definition_stopped: stopped,
        };
        Ok(answering(&out, Batch::new().put(row)).ending_in(receipt_words::ADMITTED))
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
    let digest = legacy::digest(definition);
    Ok(AdmitOfActArgs {
        agent,
        digest,
        label: definition.name.clone(),
        grant: GrantAsked {
            powers: definition.bound.verbs.iter().cloned().collect(),
        },
    })
}

/// The agent made from a definition, under the pack's own name: one name per definition, one agent per version's digest.
pub fn agent_name(definition: &Id) -> Name {
    Name::parse(&format!("{PACK}.def_{}", definition.to_hex()))
        .expect("a pack name, a dot and hex digits make a name")
}

/// The id the core gives the agent it admits for `asked` (`pack.admit_agent_of_act`): made of the pack's name, the
/// agent's name and the version's digest, so the `made` row of an admission whose answer is not at hand names it.
pub fn admitted_agent_id(asked: &AdmitOfActArgs) -> PersonId {
    PersonId::of(&[
        PACK.as_str().as_bytes(),
        asked.agent.as_str().as_bytes(),
        &asked.digest.0,
    ])
}

/// The key of a `made` row: the definition's id first (`made_from` reads by it), then the agent's.
pub(super) fn made_key(definition: &Id, agent: &Id) -> RowKey {
    let mut key = definition.to_stored().to_vec();
    key.extend_from_slice(&agent.to_stored());
    RowKey::new(kinds::MADE, key)
}
