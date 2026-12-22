//! `keepsake.talk`: the verified file of a kept model and a text go to the model slot, and every
//! branch comes back, or one refusal. Nothing of a talk is stored.

use super::*;
use crate::forms::{Branch, BranchesReply, TalkArgs, plain_hash};
use crate::leans_on::{MODEL_SLOT, MODEL_SLOT_CONTINUE};
use crate::{MAX_BRANCHES, MAX_OUTPUT_TOKENS};
use core_pack_api::rows::store::CORE_PREFIXES;
use core_pack_api::{PortAnswer, PortCall};

/// `model.form.continuation` in its postcard order, spelled here because packs share a contract
/// and not a crate. The slot is handed the file itself, never a name or a handle for it.
#[derive(Serialize)]
struct Continuation {
    #[serde(with = "plain_hash")]
    hash: BlobHash,
    size: u64,
    #[serde(with = "core_pack_api::rows::form::bytes")]
    bytes: Vec<u8>,
    text: String,
    temperature: f32,
    top_k: u32,
    top_p: f32,
    max_output_tokens: u32,
    seed: u32,
    n: u32,
}

/// `model.form.continuations`, the slot's answer.
#[derive(Deserialize)]
struct Continuations {
    #[serde(with = "plain_hash")]
    hash: BlobHash,
    branches: Vec<Branch>,
}

pub(super) fn talk(
    cx: &ActContext,
    view: &dyn View,
    args_bytes: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    let args: TalkArgs = decode_strict(args_bytes)?;
    check_domains(&args)?;
    let _caller = direct_person(cx, core)?;
    check_limits(&args, &cx.settings)?;
    let TalkArgs { id, seed, n, .. } = args;
    let bytes = read_kept_bytes(cx, view, core, id)?;
    let hash = BlobHash::of(&bytes);
    let request = encode_postcard(&Continuation {
        hash,
        size: bytes.len() as u64,
        bytes,
        text: args.text,
        temperature: args.temperature,
        top_k: args.top_k,
        top_p: args.top_p,
        max_output_tokens: args.max_output_tokens,
        seed,
        n,
    });
    let slot = PortCall::new(MODEL_SLOT, MODEL_SLOT_CONTINUE);
    let branches = match core.call_port(&slot, &request, None) {
        PortAnswer::Answered(answer) => whole_answer(&answer, hash, seed, n),
        PortAnswer::Refused(refusal) if is_the_gates(&refusal.word) => return Err(refusal),
        // What the slot says of its failure is dropped: it could hold the text or name a worker.
        _ => None,
    };
    let branches = branches.ok_or_else(cannot_continue)?;
    Ok(Answer {
        output: encode_postcard(&BranchesReply { id, branches }),
        ..Answer::default()
    })
}

/// Refuses what the form can spell and no draw can use.
fn check_domains(args: &TalkArgs) -> Result<(), Refusal> {
    let rules = [
        (
            args.temperature.is_finite() && args.temperature >= 0.0,
            "temperature must be finite and at least 0",
        ),
        (
            args.top_p > 0.0 && args.top_p <= 1.0,
            "top_p must be above 0 and at most 1",
        ),
        (
            args.max_output_tokens >= 1,
            "max_output_tokens must be at least 1",
        ),
        (args.seed != u32::MAX, "seed must be at most 4294967294"),
        (args.n >= 1, "n must be at least 1"),
    ];
    match rules.iter().find(|(holds, _)| !holds) {
        Some((_, why)) => Err(invalid(why)),
        None => Ok(()),
    }
}

/// Both settings are asked live at every talk. Zero for either turns talk off, and so does a
/// value that cannot be read. A request over a limit is refused, never cut down to fit.
fn check_limits(args: &TalkArgs, settings: &SettingsInForce) -> Result<(), Refusal> {
    let live = |key: &Name| match settings.get(key) {
        Some(Value::Int(most)) if *most > 0 => Ok(*most),
        _ => Err(unavailable(&format!("{key} allows no talk"))),
    };
    let (branches, tokens) = (live(&MAX_BRANCHES)?, live(&MAX_OUTPUT_TOKENS)?);
    if i64::from(args.n) > branches {
        return Err(invalid(&format!("n is more than {MAX_BRANCHES} allows")));
    }
    if i64::from(args.max_output_tokens) > tokens {
        return Err(invalid(&format!(
            "max_output_tokens is more than {MAX_OUTPUT_TOKENS} allows"
        )));
    }
    Ok(())
}

/// The core refuses in the words of its own notions, and no pack may take one of those.
fn is_the_gates(word: &Name) -> bool {
    CORE_PREFIXES.iter().any(|notion| word.is_under(notion))
}

/// The same for every failure of the slot. It never says which.
fn cannot_continue() -> Refusal {
    Refusal::new(
        words::CANNOT_CONTINUE,
        "the model slot did not continue the text",
    )
}

/// The seed of each branch, in order. `u32::MAX` would ask for a random draw, so the count goes
/// from the seed before it to zero.
fn seeds(first: u32, n: u32) -> impl Iterator<Item = u32> {
    (0..n).map(move |i| ((u64::from(first) + u64::from(i)) % u64::from(u32::MAX)) as u32)
}

/// Every branch that was asked for, drawn from this very file, or `None`.
fn whole_answer(answer: &[u8], hash: BlobHash, seed: u32, n: u32) -> Option<Vec<Branch>> {
    let reply: Continuations = decode_strict(answer).ok()?;
    let drawn = reply.branches.iter().map(|branch| branch.seed);
    (reply.hash == hash && drawn.eq(seeds(seed, n))).then_some(reply.branches)
}

#[cfg(test)]
mod unit_tests {
    use super::*;
    use crate::forms::Finish;
    use proptest::prelude::*;

    /// Any first seed, and often one so near the last that the count passes it.
    fn first_seed() -> impl Strategy<Value = u32> {
        prop_oneof![0..u32::MAX, u32::MAX - 8..u32::MAX]
    }

    proptest! {
        #[test]
        fn seeds_count_up_and_go_from_the_last_one_to_zero(first in first_seed(), n in 1u32..32) {
            let drawn: Vec<u32> = seeds(first, n).collect();
            prop_assert_eq!((drawn.len(), drawn[0]), (n as usize, first));
            for pair in drawn.windows(2) {
                let next = if pair[0] == u32::MAX - 1 { 0 } else { pair[0] + 1 };
                prop_assert_eq!(pair[1], next);
            }
        }

        #[test]
        fn an_answer_is_every_branch_from_this_file_or_nothing(
            first in first_seed(),
            drawn in proptest::collection::vec((".{0,6}", any::<bool>()), 1..8),
            at in any::<proptest::sample::Index>(),
            other in 1u32..,
        ) {
            let hash = BlobHash::of(b"this file");
            let branch = |(seed, (text, stopped))| {
                let finish = if stopped { Finish::Stop } else { Finish::Length };
                Branch { seed, text, finish }
            };
            let branches: Vec<Branch> = seeds(first, u32::MAX).zip(drawn).map(branch).collect();
            let n = branches.len() as u32;
            let whole = encode_postcard(&(hash, &branches));
            prop_assert_eq!(whole_answer(&whole, hash, first, n), Some(branches.clone()));

            for wrong in [n - 1, n + 1] {
                prop_assert_eq!(whole_answer(&whole, hash, first, wrong), None);
            }
            prop_assert_eq!(whole_answer(&whole, BlobHash::of(b"another"), first, n), None);
            for end in 0..whole.len() {
                prop_assert_eq!(whole_answer(&whole[..end], hash, first, n), None);
            }
            let trailed = [&whole[..], &[0]].concat();
            prop_assert_eq!(whole_answer(&trailed, hash, first, n), None);
            let mut one_moved = branches;
            let at = at.index(one_moved.len());
            one_moved[at].seed = one_moved[at].seed.wrapping_add(other);
            let one_moved = encode_postcard(&(hash, &one_moved));
            prop_assert_eq!(whole_answer(&one_moved, hash, first, n), None);
        }
    }
}
