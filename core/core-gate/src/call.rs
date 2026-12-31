//! G6-call: `Gate::call` (step 2, 4.4 `call`; step 3, 1.17): the life of one act from "called"
//! to refused, held, applied, or intent written.
//!
//! SEAM (keep the names and signatures): [`Gate::call`], [`run`], [`resume_held`],
//! [`drop_held`].
//!
//! The order `run` keeps (`NOTES-G6-CALL.md` sets it beside the design's order, with why):
//! 1. the verb in the table of verbs, then the caller proved against a challenge made for this
//!    call ([`Gate::challenge_for`]); a refusal here writes nothing (no proved actor to name);
//! 2. the repeat (GA-3), after the proof: the digest of a request names the proved actor;
//! 3. the judgement, G3's steps in G3's order but Check-in's: the copy (GA-10), the frame, the
//!    power, the Settings, the readers, the audience; then the hooks before the verb (a rewrite is
//!    judged again); then Check-in (GA-8: a read never waits) and Line;
//! 4. a wait: ONE commit of the held act and its ask ([`held`]);
//! 5. money: the hold in a commit of its own before the act's;
//! 6. the body, with no lock held: a core verb with [`CoreFacts`]; a pack's body through the
//!    narrowed view with [`nested::GateCalls`] as its `CoreCalls`; the verbs whose step needs the
//!    Gate's hands are routed by [`hands`];
//! 7. after the body: the batch checked, the audience bound, the hooks after the verb, the drafts
//!    signed ([`sign`], each by the key its kind names);
//! 8. the write: judged again on the newest state (GA-2), the rows read pinned, one commit, whose
//!    door folds the signed acts as one run and refuses the whole plan when one does not count; a
//!    paid act whose effect is inside the Store settles its hold in that commit (LN-3); a stale
//!    batch is followed by a commit of the refusal's receipt alone (GA-6);
//! 9. after the commit: the folded state made again from rows in a vault with no root; the tables
//!    built again when the catalogue changed.
//!
//! For the builders of `tick` and `effect`: [`run`] (a due job: `Origin::Job`), [`resume_held`]
//! and [`drop_held`] (from Check-in's `checkin.settled` marker; [`resume_held_clearing`] and
//! [`drop_held_clearing`] clear that marker in the act's own commit), [`held::HeldAct`],
//! [`held::held_key`], [`held::read_held`], [`words()`] and [`purposes`] (for `tables.rs`).
//!
//! The joins of wave 5 (`NOTES-J1.md`): the 15 verbs that need the Gate's hands run through
//! [`hands`]; an act whose body collected outside requests commits them with
//! `effect::journal_with` and ends "intent written" (`CallAnswer::Done` with that receipt end:
//! the fixed `CallAnswer` has no variant for it); a due job enters [`run`] as `Origin::Job`, its
//! verb the job's own name, its actor the pack under its own Grant.

pub(crate) mod arming;
mod closed_write;
pub mod connection;
mod funding;
pub(crate) mod hands;
pub(crate) mod heard;
mod held;
mod inward;
pub(crate) mod pack_batch_once;
pub(crate) mod required_power;
mod room_seat;
pub(crate) use held::{ask_an_owner, no_longer_asked, read_stands, rows_under_hold};
#[cfg(test)]
mod bound_fill_tests;
pub(crate) mod hooks;
#[cfg(feature = "opened_for_its_tests")]
#[doc(hidden)]
pub mod invitee;
#[cfg(not(feature = "opened_for_its_tests"))]
pub(crate) mod invitee;
mod made_with;
#[cfg(feature = "opened_for_its_tests")]
#[doc(hidden)]
pub mod measurement;
#[cfg(not(feature = "opened_for_its_tests"))]
pub(crate) mod measurement;
#[cfg(feature = "opened_for_its_tests")]
#[doc(hidden)]
pub mod nested;
#[cfg(not(feature = "opened_for_its_tests"))]
pub(crate) mod nested;
pub(crate) mod opening;
pub(crate) mod owner_access;
mod paid;
mod plain_read;
mod read_handle;
#[cfg(test)]
mod read_rows_tests;
pub mod read_view;
mod recall;
#[cfg(test)]
mod receipt_words_tests;
pub(crate) mod run_cut;
pub(crate) mod run_proposal;
pub(crate) mod session_evidence;
mod shallow_read;
// Both the reusable connections and the named reply streams belong to this open
// Gate. A new book on reopen has neither the old readers nor permission to resend.
#[path = "call"]
pub(crate) mod session {
    use super::{Flight, FrozenOrigin, read_held, read_waiting};
    mod session;
    pub use session::RunScope;
    pub(crate) use session::*;

    #[derive(Default)]
    pub(crate) struct SessionBook {
        lanes: session::SessionBook,
        pub(crate) named:
            std::collections::BTreeMap<crate::effect::IntentKey, crate::effect::rows::Pending>,
        pub(crate) duplex: std::collections::BTreeMap<
            crate::effect::IntentKey,
            crate::effect::duplex::PendingDuplex,
        >,
        // The meter calls back into proved_unsent synchronously. Keep the
        // issuer's word for that exact return, not a transport failure.
        pub(crate) denied: Option<(crate::effect::IntentKey, core_base::register::Name)>,
        // Persisted atomically in handover when meter::named::finish calls proved_unsent.
        pub(crate) duplex_end: Option<(
            crate::effect::IntentKey,
            crate::effect::duplex::DuplexEndRecord,
        )>,
        pub(crate) recovered: bool,
    }

    impl std::ops::Deref for SessionBook {
        type Target = session::SessionBook;
        fn deref(&self) -> &Self::Target {
            &self.lanes
        }
    }
    impl std::ops::DerefMut for SessionBook {
        fn deref_mut(&mut self) -> &mut Self::Target {
            &mut self.lanes
        }
    }
}
mod setting_proposal;
pub(crate) mod sign;
pub mod subscription;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_joins;
#[cfg(test)]
mod tests_round3;
#[cfg(feature = "opened_for_its_tests")]
#[doc(hidden)]
pub mod waiting;
#[cfg(not(feature = "opened_for_its_tests"))]
pub(crate) mod waiting;
pub(crate) mod work;

pub use closed_write::opening_key;
pub use connection::BoundKey;
use funding::{Funding, hold_money, readable_draw};
pub use hands::HandedValue;
pub(crate) use held::owed_by_a_redaction;
pub use held::{
    FrozenActor, FrozenOrigin, HeldAct, HookAskContext, held_key, hook_ask_key, read_held,
    read_hook_asks,
};
pub use hooks::{HostMomentOutcome, HostMomentReq, host_moment_verb};
pub(crate) use measurement::drop_kept_of_rows_read;
pub use measurement::{HookNote, Measurement, measurement_key, read_measurement};
pub use nested::sandboxed::{sandboxed_hook_input, sandboxed_input};
use read_handle::Authority;
pub use read_handle::{GateReadHandle, PinnedRead, PureReadOutcome};
pub use session::RunScope;
pub use sign::signature_use_of; // the use a caller's own device signs a frame for ("sign this first")
pub use subscription::{ReadDeps, SubscriptionEval, is_structural_table};
pub use waiting::{WaitingAct, parked_of, read_waiting, waiting_key};
pub(crate) use waiting::{send_decided, wake_parked};

use crate::Gate;
use crate::commit::{self, KeptCall};
use crate::core_body::{part_a::project, part_b::people};
use crate::effect::{Carried, CarriedRow, JournalFacts};
use crate::judge::{self, FirstProof, Judged, Money, ProvedActor, Waits};
use crate::life::{ActMove, ActState, GATE_LIFE};
use crate::types::{
    ActHeader, CallAnswer, CallId, CallReq, CommitDone, CommitPlan, CoreFacts, HeldId, Origin,
    ReadState, Receipt, ReceiptEnd, Times,
};
use crate::verbs::{VerbBody, VerbRow};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::port::sureness_question;
use core_checkin::{GoBasis, GuardedEffect, Here};
use core_decls::grant::{Holder, HolderKind};
use core_grant::Allowed;
use core_line::{HeldFor, HoldId, HoldRequest, NotHappened, ThisMachine, Unit};
use core_machine::MachineId;
use core_pack_api::{AnswerNotAtHand, AskedToRead};
use core_people::Challenge;
use core_rows::scope::Place;
use core_rows::store::{Batch, Expected, Marker, RowKey, View};
use core_rows::time::{Step, StepHandle};
use core_setting::SettingPlace;
use core_vault::SignedAct;
use std::collections::BTreeSet;

/// The words a refusal of this module can end in (joined into `crate::words::words()` at the merge).
pub mod words {
    use core_base::register::Name;
    /// The inner act of a body's call waits for an ask: the body cannot have its answer now.
    pub const NESTED_ACT_HELD: Name = Name::new("gate.nested_act_held");
    /// A body's call of another verb would pass the bound on calls inside calls.
    pub const NESTED_TOO_DEEP: Name = Name::new("gate.nested_too_deep");
    /// The Gate's step for a verb that needs its hands (a keystore, a ticket, a whole view, a
    /// signed act first) is not built for this verb; the reason names what is missing.
    pub const HANDS_NOT_BUILT: Name = Name::new("gate.hands_not_built");
    /// A secret's value travels in the input; an act that carries one is never held (verbs-b-14).
    pub const VALUE_NEVER_HELD: Name = Name::new("gate.value_never_held");
    /// A due job's firing is judged as the pack's verb of the job's name, and there is none.
    pub const JOB_NOT_A_VERB: Name = Name::new("gate.job_not_a_verb");
    /// A due job names a pack that does not declare it, or a verb of another pack.
    pub const JOB_NOT_THE_PACKS: Name = Name::new("gate.job_not_the_packs");
    /// A hook before the verb said to skip it; the caller gets its reason.
    pub const SKIPPED_BY_HOOK: Name = Name::new("gate.skipped_by_hook");
    /// The key of a call names a receipt this machine does not hold.
    pub const KEPT_RECEIPT_MISSING: Name = Name::new("gate.kept_receipt_missing");
    /// A pack's entry that hears an outcome reaches a guarded effect: an outcome is told with no ask, so this
    /// entry is not called (card T12).
    pub const OUTCOME_ENTRY_GUARDED: Name = Name::new("gate.outcome_entry_guarded");
    /// A pack's entry that hears changes reaches a guarded effect, or would wait on an inner act that is held: a
    /// change is told with no ask and its stretch is done in one commit, so this entry is not run (need G2).
    pub const HEARING_ENTRY_GUARDED: Name = Name::new("gate.hearing_entry_guarded");
    /// A paid job's firing that would wait for an ask is not held for money and does not fire.
    pub const PAID_FIRING_WOULD_WAIT: Name = Name::new("gate.paid_firing_would_wait");
    /// A body called a port operation that answers inside the vault's machines and named no filler: the core keeps
    /// no default filler (need G1).
    pub const PORT_NAMES_NO_FILLER: Name = Name::new("gate.port_names_no_filler");
    /// The pack a port call names as its filler has no entry that fills that operation of that port.
    pub const NOT_A_FILLER: Name = Name::new("gate.not_a_filler");
    /// A fill that landed (or is held) is asked again by the same outer act with another filler or another request:
    /// the slot is bound to the first, and the same fill is not done a second time under another binding.
    pub const FILL_CHANGED: Name = Name::new("gate.fill_changed");
    /// A body staged more large bytes than a bound in force allows: at once, or in all for its act (need G3). The
    /// refusal names the Setting.
    pub const LARGE_BYTES_OVER_BOUND: Name = Name::new("gate.large_bytes_over_bound");
    /// A batch's use of large bytes binds nothing: it names a row the batch does not put, or bytes this very act
    /// did not stage (a hash alone, of bytes another row keeps, opens nothing).
    pub const LARGE_BYTES_USE_REFUSED: Name = Name::new("gate.large_bytes_use_refused");
    /// A read of large bytes names no row the act's view gives that uses them: the one word for a row that is not
    /// there, a row the view hides, and a row that does not use those bytes.
    pub const NO_SUCH_LARGE_BYTES: Name = Name::new("gate.no_such_large_bytes");
    /// A read of large bytes asks for a stretch that ends past their end.
    pub const RANGE_PAST_THE_END: Name = Name::new("gate.range_past_the_end");
    /// A body's answer arms or disarms what it may not (need G81): a job its pack did not declare, a row outside
    /// its pack's own tables, a row its act neither puts nor may read, or it arms from a read.
    pub const ARM_REFUSED: Name = Name::new("gate.arm_refused");
    /// A body's answer enqueues work it may not (need G4): a kind its pack did not declare, or from a read.
    pub const ENQUEUE_REFUSED: Name = Name::new("gate.enqueue_refused");
    /// The entry of a kind of work would be held: it reaches a guarded effect, declares itself one-way, or waits
    /// on an inner act that is held. A try is run with no ask and ended in one commit, so this try fails.
    pub const WORK_ENTRY_GUARDED: Name = Name::new("gate.work_entry_guarded");
    /// The entry of a pack that fills a core port would be held: it reaches a guarded effect, declares itself
    /// one-way, is outside reversible work, leaves the vault as an effect, or waits on an inner act that is held.
    /// A port's answer is run with no ask and never held, so this entry is refused.
    pub const PORT_FILL_GUARDED: Name = Name::new("gate.port_fill_guarded");
    /// A body's call of another pack's verb names among the rows its run binds (`ActInput::binds`) a row of that
    /// pack's own kind that the pack does not declare nameable by its callers (`Declaration::named_by_callers`): the
    /// act is not held with it (need MR-11).
    pub const NAMED_ROW_NOT_NAMEABLE: Name = Name::new("gate.named_row_not_nameable");
    /// The Owner-access opening a body relied on no longer stood at commit.
    pub const OWNER_ACCESS_CHANGED: Name = Name::new("gate.owner_access_changed");

    pub fn words() -> Vec<Name> {
        vec![
            NESTED_ACT_HELD,
            NESTED_TOO_DEEP,
            HANDS_NOT_BUILT,
            VALUE_NEVER_HELD,
            JOB_NOT_A_VERB,
            JOB_NOT_THE_PACKS,
            SKIPPED_BY_HOOK,
            KEPT_RECEIPT_MISSING,
            OUTCOME_ENTRY_GUARDED,
            HEARING_ENTRY_GUARDED,
            PAID_FIRING_WOULD_WAIT,
            PORT_NAMES_NO_FILLER,
            NOT_A_FILLER,
            FILL_CHANGED,
            LARGE_BYTES_OVER_BOUND,
            LARGE_BYTES_USE_REFUSED,
            NO_SUCH_LARGE_BYTES,
            RANGE_PAST_THE_END,
            ARM_REFUSED,
            ENQUEUE_REFUSED,
            WORK_ENTRY_GUARDED,
            PORT_FILL_GUARDED,
            NAMED_ROW_NOT_NAMEABLE,
            OWNER_ACCESS_CHANGED,
            core_pack_api::runner::STEP_NOT_WAITING,
            core_pack_api::runner::IMPORT_NOT_NAMED,
            core_pack_api::runner::GUEST_NOT_STAGED,
            core_pack_api::runner::REPLAY_DIVERGED,
        ]
    }
}

/// The words of this module, for `tables::gate_word_lists` (see `NOTES-J1.md`, "For the owners").
#[cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "joined by `tables.rs`, whose owner adds the line NOTES-J1.md names"
    )
)]
pub(crate) fn words() -> Vec<Name> {
    words::words()
}

/// The purposes this module makes ids under: besides those declared elsewhere (`CallId`'s for a nested call, G3's
/// for a pack's holder and an effect, G5's for a request), the one of an act's random bytes.
pub(crate) fn purposes() -> Vec<core_base::fingerprint::Purpose> {
    vec![
        PURPOSE_ACT_RANDOM,
        core_decls::grant::PURPOSE_OWNER_OPEN_SETTING,
        nested::runner::PURPOSE_RUNNER_HANDLE,
        nested::runner::PURPOSE_RUNNER_ACT,
        run_cut::PURPOSE_RUN_CUT,
        run_cut::PURPOSE_AGENT_RUN,
        held::PURPOSE_POLICY_HOLD_EFFECT,
    ]
}

/// The purpose of an act's random bytes and of the seed of an act a body called (needs HEALTH-RANDOM, ESIGN-LINK).
pub(crate) const PURPOSE_ACT_RANDOM: core_base::fingerprint::Purpose =
    core_base::fingerprint::Purpose::new("gate.act_random");

impl Gate {
    /// One call of a verb by a host, for a person or a machine.
    ///
    /// A host names a core verb's input and output forms by their Rust types in
    /// `core_body::part_a::<notion>` and `core_body::part_b::<notion>`; the declaration carries only
    /// the form's name (`VerbDecl::input`, here `people.invite_args`), so the host must know which
    /// type that name stands for.
    ///
    /// ```
    /// use core_gate::core_body::part_b::people::{InviteArgs, Invited, INVITE};
    /// use core_gate::open::{OpenArgs, Start, StoreAt};
    /// use core_gate::{CallAnswer, CallId, CallReq, Gate, Ports, Times};
    ///
    /// let times = Times { recording: core_rows::scope::Moment(1_000), authority: core_rows::scope::Moment(1_000) };
    /// let mut gate = Gate::open(OpenArgs {
    ///     store: StoreAt::InMemory,
    ///     keystore: core_secret::Keystore::in_memory(),
    ///     compiled: Vec::new(),
    ///     bodies: Vec::new(),
    ///     ports: Ports::default(),
    ///     start: Start::OwnersKey,
    ///     first_person: "Ann".into(),
    ///     times,
    /// })
    /// .expect("a vault of start A");
    /// let call = CallId::of(&[b"the host's first invite"]);
    /// let presented = gate.present_signing_key(call, times).expect("the owner's key is on this machine");
    /// let args = InviteArgs { kind: core_people::PersonKind::Human, label: "Bob".into(), lasts: 86_400_000, by_link: false, asks_account: false };
    /// let input = core_pack_api::ActInput { args: postcard::to_allocvec(&args).unwrap(), ..Default::default() }.encode();
    /// let req = CallReq { call, verb: INVITE, input, presented, for_whom: None, place: core_vault::log::log_place() };
    /// match gate.call(req, times) {
    ///     CallAnswer::Done { output, .. } => {
    ///         let invited: Invited = postcard::from_bytes(&output).unwrap();
    ///         assert_ne!(invited.person.0, invited.invitation.0);
    ///     }
    ///     other => panic!("the Owner invites: {other:?}"),
    /// }
    /// ```
    // TRIAL[gate-j1-13]: a verb's declaration names its input and output forms only by a name (`VerbDecl::input`), with no schema; a host learns which Rust type a name stands for from the code, so the forms are made public in `core_body` and named there.
    pub fn call(&mut self, req: CallReq, times: Times) -> CallAnswer {
        connection::dispatch_host_call(self, req, None, times)
    }

    /// [`Gate::call`] for a call whose challenge the host handed out earlier, at `asked` ([`Gate::challenge_for`]).
    /// The caller's proof is checked against that challenge. Everything after the proof is at `times`, the moment
    /// of the dispatch: the judgement of the caller's power, the check again before the commit, the rows' stamps
    /// and the receipt.
    pub fn call_asked_at(&mut self, req: CallReq, asked: Times, times: Times) -> CallAnswer {
        self.asked_at = Some((req.call, asked.authority));
        let answer = self.call(req, times);
        self.asked_at = None;
        answer
    }

    /// "Sign this first" (card T23): the frames the call `call` asked the caller's own device to sign, after it was
    /// answered `gate.sign_this_first`. The device signs each as it stands (`core_vault::SignedAct::sign`), the
    /// host hands them in ([`Gate::hand_signed_acts`]) and tells the same call again, with a proof for it as
    /// before. A call that needs several acts of that key asks for one a round. Empty for any other call.
    ///
    /// The readout is the asking seat's alone (ARCH-0028: a credential determines the slice it may read; a call's
    /// name is an identifier, not that credential): `presented` is a key's signature over the challenge of `call`
    /// made at `asked` ([`Gate::challenge_for`]), as a call is proved, and only the frames that key must sign are
    /// given (a recovery kit proves by its authority key, the key its frames are signed by). No proof, a proof that
    /// does not verify, or another key's: the empty answer, as for any other call.
    pub fn acts_to_sign(
        &self,
        call: CallId,
        presented: &core_people::Presented,
        asked: Times,
    ) -> Vec<core_vault::ActBody> {
        let (core_people::Presented::Key { key, signature }
        | core_people::Presented::Kit { key, signature, .. }) = presented
        else {
            return Vec::new();
        };
        if !core_secret::verify(
            key,
            core_people::proof::PURPOSE_CALLER_PROOF,
            &self.challenge_for(call, asked).message(),
            signature,
        ) {
            return Vec::new();
        }
        self.own_key
            .asked(call)
            .into_iter()
            .filter(|frame| frame.signer == *key)
            .collect()
    }

    /// Hands in what the caller's own device signed for `call`, for the next telling of that call alone. An act
    /// this Gate did not ask for under that id, or one that is no longer the act the call makes, is not taken: the
    /// call asks again. Nothing is written here, and nothing is taken on the caller's word: the act's signature
    /// is checked, and the fold judges it as that key's own act.
    pub fn hand_signed_acts(&self, call: CallId, acts: Vec<core_vault::SignedAct>) {
        self.own_key.hand(call, acts);
    }

    /// The proof the key this machine signs with gives for the call `call` at `times`: its
    /// signature over [`Gate::challenge_for`] under People's caller-proof purpose. In start A that
    /// key is the owner's, made by `open` inside the keystore the host handed over. `None` when this
    /// machine keeps no signing key (start C).
    // TRIAL[gate-j1-12]: `open` makes the owner's key inside the keystore the host hands over and gives neither its handle nor a signing back, so a host outside the crate could prove nobody in a vault of start A; built: the Gate signs its own challenge with the key it signs with, for the host that holds it.
    pub fn present_signing_key(
        &self,
        call: CallId,
        times: Times,
    ) -> Option<core_people::Presented> {
        let key = self.signing_key?;
        let public = self.keystore.public(&key)?;
        let message = self.challenge_for(call, times).message();
        let signature =
            self.keystore
                .sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &message)?;
        Some(core_people::Presented::Key {
            key: public,
            signature,
        })
    }

    /// The proof this machine's own key (the key its MachineId is made from) gives for `call` at
    /// `times` under People's caller-proof purpose: used by the local host issuer to call direct
    /// machine-scoped verbs such as `gpu.result.observe` and `gpu.result.finish`.
    pub fn present_machine_key(
        &self,
        call: CallId,
        times: Times,
    ) -> Option<core_people::Presented> {
        let key = self.own_machine_key()?;
        let public = self.keystore.public(&key)?;
        let message = self.challenge_for(call, times).message();
        let signature =
            self.keystore
                .sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &message)?;
        Some(core_people::Presented::Key {
            key: public,
            signature,
        })
    }

    /// Our host's vouch that `person` signed in to the account `subject` at this machine, for a challenge of this
    /// Gate (card T23, join line D16): the signature of the key that roots a hosted vault over People's message
    /// that names the account. `subject` is the host's own opaque id for the signed-in account, the value an
    /// accept by account bound: a sign-in to another account of this machine proves nobody. The host calls it only
    /// after ITS OWN sign-in of that person: the Gate sees no session, and whoever holds this door holds our
    /// host's word. Whom the vouch proves stays People's (`core_people::prove`).
    /// `None` on a vault our host does not root, and where this machine does not keep that key.
    pub fn vouch_for_sign_in(
        &self,
        challenge: &Challenge,
        person: core_people::PersonId,
        subject: Id,
    ) -> Option<core_people::Presented> {
        let vouch = self.host_signs(
            core_people::proof::PURPOSE_SIGN_IN_VOUCH,
            &challenge.account_sign_in_message(person, &subject),
        )?;
        Some(core_people::Presented::Account {
            person,
            subject,
            vouch,
        })
    }

    /// Our host's vouch that `person`, the invitee of `invitation` who is not in yet, signed in to the account
    /// `subject` to accept it (card T23): People's own purpose and message for an invitee, so a member's vouch is
    /// never an invitee's, nor one invitation's another's. It proves the right to accept that invitation and
    /// nothing else (`core_people::invitee::prove_invitee_by_vouch`). `None` as [`Gate::vouch_for_sign_in`].
    pub fn vouch_for_invitee_sign_in(
        &self,
        challenge: &Challenge,
        invitation: &core_people::InvitationId,
        person: core_people::PersonId,
        subject: Id,
    ) -> Option<core_people::Presented> {
        let message =
            core_people::invitee::invitee_sign_in_message(challenge, invitation, person, &subject);
        let vouch = self.host_signs(
            core_people::invitee::PURPOSE_INVITEE_SIGN_IN_VOUCH,
            &message,
        )?;
        Some(core_people::Presented::SignIn { person, vouch })
    }

    /// Our host's attestation that `person` logged in AGAIN at `at` (card T23-FIRST-KEY's fresh login: the password
    /// typed again, or the outside provider's login done again), for this vault and this machine. The host calls it only right after
    /// ITS OWN fresh login of that person, with that moment: whoever holds this door holds our host's word. It opens a
    /// sudo mode once, within Check-in's window after `at`; it proves nothing else. `None` as [`Gate::vouch_for_sign_in`].
    pub fn attest_fresh_login(
        &self,
        person: core_people::PersonId,
        at: core_rows::scope::Moment,
    ) -> Option<core_people::proof::FreshLogin> {
        let message = core_people::proof::FreshLogin::message(
            self.folded.vault.vault(),
            self.machine,
            person,
            at,
        );
        let signature = self.host_signs(core_people::proof::PURPOSE_FRESH_LOGIN, &message)?;
        Some(core_people::proof::FreshLogin {
            person,
            at,
            signature,
        })
    }

    /// The signature of the key that roots a hosted vault; `None` elsewhere.
    fn host_signs(
        &self,
        purpose: core_base::fingerprint::Purpose,
        message: &[u8],
    ) -> Option<core_secret::Signature> {
        let core_people::Rooting::Hosted { host } = self.folded.rooting() else {
            return None;
        };
        self.keystore
            .sign(&core_secret::KeyHandle(host.id()), purpose, message)
    }

    /// The challenge a caller's key signs for the call `call` at `times` (People: "the challenge of
    /// a proof is the Gate's"). A host asks for it, has the key sign `challenge.message()` under
    /// People's caller-proof purpose, and sends the call.
    // TRIAL[gate-g6-1]: the fixed `CallReq` carries no challenge and the Gate keeps no state between a host's two steps, so the challenge is made from what both know: the vault, this machine, the call's id (the nonce) and the authority moment; a replayed proof is stopped by GA-3 (the same id gives the first answer), not by a fresh nonce.
    pub fn challenge_for(&self, call: CallId, times: Times) -> Challenge {
        challenge(&self.folded, self.machine, call, times)
    }
}

fn challenge(folded: &crate::folded::Folded, machine: Id, call: CallId, times: Times) -> Challenge {
    challenge_for_parts(folded.vault.vault(), machine, call, times.authority)
}

/// Builds the caller challenge from the vault id, machine id, call id, and authority moment.
pub(super) fn challenge_for_parts(
    vault: Option<core_vault::VaultId>,
    machine: Id,
    call: CallId,
    authority: core_rows::scope::Moment,
) -> Challenge {
    let stored = call.0.to_stored();
    let mut nonce = [0u8; 32];
    nonce.copy_from_slice(&stored[1..]);
    Challenge {
        vault,
        machine,
        nonce,
        at: authority,
    }
}

/// What leaves the Gate for the caller of an act (card T21): the receipt as that caller may see it, at the first
/// answer, at a repeat, with a held act and with a refusal alike. Inside the Gate a receipt names every key its
/// commit changed (the tick's reports and the door's own steps read them); a host's caller is handed the head as
/// stored and only the lines Scope's rule admits for it (`commit::receipt_as_seen`). The caller is the receipt's
/// proved actor, and its reader is judged on the state as the call left it: today's, also for a repeat.
fn as_its_caller_sees(gate: &Gate, answer: CallAnswer, times: Times) -> CallAnswer {
    let seen = |receipt: Receipt| {
        let versions_beside = receipt.versions_beside.clone();
        let read = gate.read_state(times);
        let shown = judge::reader_at(&read, &receipt.actor, &receipt.place)
            .and_then(|reader| commit::receipt_as_seen(&read.snapshot, &receipt.id, &reader))
            .map(|r| Receipt {
                versions_beside: versions_beside.clone(),
                ..r
            });
        shown.unwrap_or(Receipt {
            changed: Vec::new(),
            versions_beside,
            ..receipt
        })
    };
    match answer {
        CallAnswer::Done { output, receipt } => CallAnswer::Done {
            output,
            receipt: seen(receipt),
        },
        CallAnswer::Held { held, receipt } => CallAnswer::Held {
            held,
            receipt: seen(receipt),
        },
        CallAnswer::Refused { refusal, receipt } => CallAnswer::Refused {
            refusal,
            receipt: receipt.map(seen),
        },
    }
}

/// An act on its way through `run`: what was proved and what the judgement is made from.
pub(crate) struct Flight {
    pub(crate) call: CallId,
    pub(crate) row: VerbRow,
    pub(crate) origin: Origin,
    pub(crate) actor: ProvedActor,
    /// The digest of the request as it was called (GA-3); a hook's rewrite does not change it.
    pub(crate) request: Id,
    /// The input bytes the body will run with (the host's, or a hook's rewrite).
    pub(crate) input: Vec<u8>,
    /// The place the call was made at.
    pub(crate) place: Place,
    pub(crate) for_whom: Option<Holder>,
    /// A held act that is resumed: its row as read and the row's version.
    pub(crate) resumed: Option<(HeldAct, Id)>,
    /// The hold on a line this act took before its commit.
    pub(crate) hold: Option<HoldId>,
    /// The markers the commit that ends this act clears (a resumed act's `checkin.settled`).
    pub(crate) clear: Vec<Marker>,
    /// An act whose body waited on a held inner act and is run again now that the act is decided.
    pub(crate) waited: Option<waiting::Waited>,
    /// The notes the hooks before the verb added: a refusal's commit keeps them too.
    pub(crate) notes: Vec<HookNote>,
    /// What an inner act carries from its outer act, including whether it was started inside an
    /// act that itself went with no ask as a pack's own work ([`is_a_packs_own_work`]); only
    /// `run_nested` sets it, from the outer act's own judgement.
    pub(crate) from_outer: FromOuter,
    /// The act is the entry that hears (need G2): what its commit carries besides its own batch. Only
    /// [`run_heard`] sets it.
    pub(crate) heard: Option<heard::Heard>,
    /// The served floor of the hooks before the verb (decision D4): what their views served enters the act's floor.
    pub(crate) hooks_floor: Option<core_rows::readers::Readers>,
}

impl Flight {
    /// Need CRIT-RUN-ACTOR: the run of this act: for a try of a pack's own work, that work's kind, key and the actor
    /// who started it, read from its queued row; for an act a body called, the calling act's run, but only when this
    /// act's verb is of the calling body's pack: a calling act is told a run only as an act of the run's pack, so the
    /// run reaches no verb or filler of another pack, nor the acts inside it.
    fn run_of_act(&self, gate: &Gate) -> Option<core_pack_api::ActRun> {
        let Origin::Work { work, .. } = &self.origin else {
            return self
                .from_outer
                .run
                .clone()
                .filter(|_| self.from_outer.by_pack.as_ref() == Some(&self.row.owner));
        };
        let row = core_run::read_pack_work(&gate.store.snapshot(), core_run::WorkId(*work))?;
        Some(core_pack_api::ActRun {
            kind: row.kind.clone(),
            key: row.key().to_vec(),
            started_by: row.started_by,
        })
    }

    /// Needs HEALTH-RANDOM and ESIGN-LINK: the seed of this act's random bytes. The one its waiting row kept when
    /// it runs again, or the one a refusal of an earlier run under the same call id kept (c-gate-16b's MED 13); for
    /// an act a body called, one made from the calling act's seed and this call; else a fresh
    /// draw of the host's source. The caller of the act names none of them.
    fn random_seed(&self, gate: &Gate) -> [u8; 32] {
        if let Some(kept) = self
            .waited
            .as_ref()
            .and_then(|w| w.random)
            .or_else(|| kept_seed(&gate.store.snapshot(), &self.call))
        {
            return kept;
        }
        match self.from_outer.random {
            Some(outer) => {
                *Id::of(PURPOSE_ACT_RANDOM, &[&outer, self.call.0.as_bytes()]).as_bytes()
            }
            None => gate.fresh.draw(b"act random"),
        }
    }

    /// A pack wrote this act's input: a pack's body called its verb, or a hook before the verb rewrote it, which is then
    /// no longer the request as called (whose digest the act keeps, GA-3; c-secret-2's MED 12). A hook is a pack's.
    fn input_by_a_pack(&self) -> bool {
        let base = self.from_outer.unwrapped_request.unwrap_or(self.request);
        self.from_outer
            .by_pack
            .as_ref()
            .is_some_and(|p| *p != core_pack::CORE)
            || commit::request_digest(&self.as_request(), &self.actor.holder()) != base
    }

    /// c-gate-18b's MED 3: an act waits on this act's answer, on a row `waiting::inner_decided` hands it to.
    fn answer_waited_on(&self, view: &dyn View) -> bool {
        self.resumed
            .iter()
            .map(|(held, _)| held.id)
            .chain(self.waited.as_ref().map(|_| judge::held_of(self.call)))
            .any(|inner| view.get(&waiting::waiting_key(&inner)).is_some())
    }

    /// True for an act that was judged and went on before: a held act resumed, or an act run again
    /// after the inner act it waited on. Its hooks before the verb ran, and it asks nobody again.
    fn went_on_before(&self) -> bool {
        self.resumed.is_some() || self.waited.is_some()
    }

    /// The rows that leave with the commit that ends this act: the row that kept it waiting. And a wait two deep
    /// (the packs' need MR-5): when a further act waits on THIS one, the same commit owes that act's next run, and
    /// an end that is no "applied" writes its word (`refused`) on that act's row (`waiting::inner_decided`).
    /// Ruling R2 (the packs' need H2D): an answer its verb keeps nowhere (`handed`) is handed once to that act, at
    /// every depth, as it is by an inner act that was itself resumed from its ask (`waiting::Handed`).
    fn ends_the_wait(
        &self,
        view: &dyn View,
        refused: Option<&Name>,
        handed: Option<waiting::Handed>,
    ) -> Batch {
        match &self.waited {
            Some(waited) => waiting::inner_decided(
                view,
                &judge::held_of(self.call),
                refused,
                handed,
                waited.ends(view),
            ),
            None => Batch::new(),
        }
    }

    /// A resumed act refused with a receipt is over: its settled marker goes with the receipt. An outcome
    /// its pack's entry refused stays owed.
    fn cleared_by_a_refusal(&self) -> Vec<Marker> {
        if matches!(
            self.origin,
            Origin::Outcome { .. } | Origin::Work { .. } | Origin::Asked { .. }
        ) {
            Vec::new()
        } else {
            self.clear.clone()
        }
    }

    fn as_request(&self) -> CallReq {
        CallReq {
            call: self.call,
            verb: self.row.entry.decl.name.clone(),
            input: self.input.clone(),
            presented: core_people::Presented::OneMachine,
            for_whom: self.for_whom,
            place: self.place,
        }
    }

    /// Need N4: the work whose open try this act is a step of: its own for a job's firing and for a try of a pack's
    /// work, the calling act's for an act a body called. `None`: a step of no try, as a person's own call is and
    /// every act inside it, and an act that is resumed after it was held.
    pub(crate) fn work_of_try(&self) -> Option<core_run::WorkId> {
        match &self.origin {
            Origin::Job { work, .. } | Origin::Work { work, .. } => Some(core_run::WorkId(*work)),
            _ => self.from_outer.work_of_try,
        }
    }

    /// Unified heard rows for this flight: prefers the live hearing stretch (`self.heard`),
    /// falling back to kept rows carried/restored via `self.from_outer.heard_rows` (e.g. a
    /// hearing-spawned or resumed `Origin::Job` or direct nested call).
    pub(crate) fn effective_heard_rows(&self) -> Option<&[core_gate_read::types::HeardRow]> {
        self.heard
            .as_ref()
            .map(|h| h.rows.as_slice())
            .or_else(|| self.from_outer.heard_rows.as_deref().map(Vec::as_slice))
    }

    pub(crate) fn header(&self, place: Place, under: Vec<Id>) -> ActHeader {
        let actor = self.actor.holder();
        ActHeader {
            call: self.call,
            verb: self.row.entry.decl.name.clone(),
            actor,
            for_whom: self.for_whom.unwrap_or(actor),
            place,
            under,
            origin: self.origin.clone(),
            proved: self.actor.how(),
        }
    }
}

/// What an inner act carries of the act whose body called it. The Gate hands it over while that body runs; no
/// byte of a request makes it, and an act that is not an inner act carries nothing.
#[derive(Clone, Default)]
pub(crate) struct FromOuter {
    /// The call is a fill or plain nested call (`call_verb`) and the outer act went with no ask as
    /// a pack's own work (`Waits::Go(GoBasis::StandingGrant)`). Never set for a forward, a caller
    /// program call (`call_as_caller`), or an armer's program call (`run_armers_program`).
    pub(crate) inside_own_work: bool,
    /// True only when executing inside an `Origin::Outcome { .. }` callback (or a non-forwarded
    /// chain call nested inside one). Never set for hearings, jobs, host calls, or forwards.
    pub(crate) in_outcome: bool,
    /// The Owner's yes to an act further out that covers this one when it would ask (ruling R1, `held::Cover`).
    pub(crate) cover: Option<held::Cover>,
    /// This act would ask and its last judgement found it under `cover`: it is spent under the yes where it goes on,
    /// and it hands the cover on to the acts its body starts. An act that went with no ask hands nothing on.
    pub(crate) covered: std::cell::Cell<bool>,
    /// The pack whose body called this act (`CoreFacts::called_by`).
    pub(crate) by_pack: Option<Name>,
    /// The seed of the random bytes of the act whose body called this one: this act's own seed is made from it and
    /// its call, so a run of the outer act again finds the same bytes in its inner acts ([`Flight::random_seed`]).
    pub(crate) random: Option<[u8; 32]>,
    /// The run the act whose body called this one belongs to (need CRIT-RUN-ACTOR; [`Flight::run_of_act`]).
    pub(crate) run: Option<core_pack_api::ActRun>,
    /// Need N4: the work whose open try the act whose body called this one is a step of ([`Flight::work_of_try`]).
    pub(crate) work_of_try: Option<core_run::WorkId>,
    /// Need N4: what the receipt of the hold said of the act whose body called this one, when that act was held and
    /// goes on as a step of no try, or what that act was handed in turn (`made_with::handed_on`).
    pub(crate) made_with: Option<core_rows::act::MadeWith>,
    /// The seed of this act's own random bytes, once its body ran and used it ([`Flight::random_seed`]): a refusal
    /// after the body keeps it with the call id ([`seed_kept`]).
    pub(crate) drawn: std::cell::Cell<Option<[u8; 32]>>,
    /// On a failed Grant comparison the refusal receipt must not name the actual Grants.
    grant_mismatch: std::cell::Cell<bool>,
    /// Set when `body_would_answer` already bound-checked the current unchanged `Flight::input`
    /// with `sign::acting_key` during the latest `judge_flight`, preventing a second probe in
    /// `to_the_hold`.
    /// Need G34: set once this act's body began ([`run_body`]). The forward that started the act reads it when the act
    /// ends: a refusal from then on is the target's, and the step is handed the Gate's word in its place.
    pub(crate) body_began: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Row gate-run-session-lanes: the run the act whose body called this one belongs to
    /// ([`session::run_of`]), or the run a held or waiting act's frozen origin keeps: the key its
    /// sends share session lanes by. No byte of a request makes it.
    pub(crate) scope: Option<session::RunScope>,
    /// Active run-cut reference propagated down nested calls and checked before repeat.
    pub(crate) run_cut: Option<run_cut::RunCutRef>,
    /// Admissible contributors accumulated on enclosing calls and propagated into nested calls.
    pub(crate) contributors: run_cut::ContributorLedger,
    /// Frozen narrowed-run / run-proposal binding restored from `FrozenOrigin::RunBound` on
    /// resume or `run_again` and propagated in-memory to nested calls of that single approval.
    pub(crate) frozen_run_bound: Option<run_proposal::RunBoundMeta>,
    /// Live plain Run carry work id (for `CoreCalls::agent_run` on plain Run carry sessions).
    pub(crate) plain_carry_work: Option<core_run::WorkId>,
    /// Parsed launch-time `RunCut` consumed at a declared Run entry for the proved caller itself.
    pub(crate) launch_cut: Option<core_pack_api::carry::RunCut>,
    /// Launch-time ceiling frozen at hold time when a cut launch waited for Check-in approval.
    pub(crate) launch_hold_ceiling: Option<run_cut::ceiling::LaunchCeiling>,
    /// Refusal recorded when a malformed or misapplied run-cut wrapper arrived after actor proof.
    pub(crate) launch_cut_err: Option<Refusal>,
    /// Original pre-hook launch place of a cut launch (rewrites may not expand it).
    pub(crate) original_launch_place: Option<Place>,
    /// Request digest computed on unwrapped input bytes so unwrapping never looks like a rewrite.
    pub(crate) unwrapped_request: Option<Id>,
    /// Trusted sole-Owner caller-program opening provenance (`InnerCaller::Program` only).
    pub(crate) program_opening: Option<nested::opening::ProgramOpeningOrigin>,
    /// Resumed claim-setting proposal committing under the approving current holder's authority.
    setting_proposal_commit: Option<Box<(setting_proposal::SettingProposalRecord, Id)>>,
    /// The verified `(Challenge, Presented)` of a top-level host call, carried so a shallow
    /// machine can forward the caller's exact cryptographic proof to a peer on demand.
    pub(crate) peer_auth: Option<(Challenge, core_people::Presented)>,
    /// Need ROOM-N3 (Design 12:33 + 14:01): kept rows of the stretch handed to the immediately
    /// enclosing hearing entry, propagated one hop to its direct nested calls (`scope.read_roster`
    /// and `dispatch.wake`). `None` for every other act.
    pub(crate) heard_rows: Option<std::sync::Arc<Vec<core_gate_read::types::HeardRow>>>,
    /// Deduplicated Gate-proved destination places from enclosing frames (`shows_to != Caller`),
    /// propagated in-memory without altering `Origin::Nested` or `FrozenOrigin`.
    pub(crate) proved_destination_places: Vec<Place>,
    /// Genuine door deposit handle sealed by `hands::deposit_at_the_door` for this single flight.
    /// Defaults to `None` in every `Flight` literal (including `hold_before`) and resets to `None`
    /// on `Clone` so no derived or nested flight can inherit another flight's door deposit.
    deposited: DoorDeposit,
}

/// Pending deposit handle proved by `hands::deposit_at_the_door` for a single `Flight`.
/// Private to `call.rs` and reset on `Clone` so no other module or derived flight can forge or
/// inherit it.
#[derive(Default)]
struct DoorDeposit(Option<core_secret::custody::PendingHandle>);

impl Clone for DoorDeposit {
    fn clone(&self) -> Self {
        Self(None)
    }
}

impl FromOuter {
    /// What a held or waiting act carries as it goes on, read from its frozen origin: the pack whose
    /// body called it, and the run the origin keeps (none for a row written before).
    fn of_row(origin: &FrozenOrigin) -> FromOuter {
        let by_pack = origin.called_by();
        let frozen_run_bound = origin.run_bound().cloned();
        let run_cut = frozen_run_bound.as_ref().map(|b| b.run_cut);
        FromOuter {
            by_pack,
            scope: origin.scope(),
            run_cut,
            frozen_run_bound,
            ..FromOuter::default()
        }
    }

    fn of_row_in(origin: &FrozenOrigin, read: &ReadState) -> FromOuter {
        let mut out = Self::of_row(origin);
        if let Some(pairs) = origin.heard_rows() {
            let rows: Vec<_> = pairs
                .iter()
                .filter_map(|(key, basis)| {
                    let row = read.snapshot.get(key)?;
                    if row.stamp.basis != *basis {
                        return None;
                    }
                    core_gate_read::types::HeardRow::of_kept(read, key, &row)
                })
                .collect();
            out.heard_rows = Some(std::sync::Arc::new(rows));
        }
        out
    }
}

/// What an inner act read, handed up to the act whose body called it (need G1, the second reading's fourth heavy
/// finding): the keys its view served and what the view proved of their sources, with those of the acts inside it.
/// The outer act binds its audience over the sources and records the keys beside its own, so its kept answer is
/// given again only while every row an inner answer was made from is still there to be read.
#[derive(Clone, Debug)]
pub(crate) struct InnerRead {
    pub(crate) served: Vec<RowKey>,
    pub(crate) sources: core_scope::reader::Sources,
    /// The inner act, or an act inside it, read large bytes (need G3): the act that was handed its answer keeps none.
    pub(crate) read_bytes: bool,
    /// The served floor of the inner act and the acts inside it (decision D4): it enters the floor of the act it was
    /// handed up to. Absent for an answer kept or handed from an earlier act: an act served a held row keeps and hands
    /// no answer until the carriers are stamped ([`commit::words::HELD_FLOOR_NOT_CARRIED`]).
    pub(crate) floor: Option<core_rows::readers::Readers>,
    /// Whether this inner act (or one inside it) served a held row through a cross-pack helper.
    pub(crate) held_from_helper: bool,
}

impl InnerRead {
    /// The sources of an act's own view with those of its inner acts: unproved when any of them is.
    fn joined(
        own: core_scope::reader::Sources,
        inside: &[InnerRead],
    ) -> core_scope::reader::Sources {
        use core_scope::reader::Sources;
        inside
            .iter()
            .fold(own, |all, inner| match (all, &inner.sources) {
                (Sources::Proved(mut a), Sources::Proved(b)) => {
                    a.extend(b.iter().cloned());
                    Sources::Proved(a)
                }
                _ => Sources::Unproved,
            })
    }
}

/// Where in the life of the act a refusal comes, for the move it passes in `GATE_LIFE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// "called: prove and judge", or a resumed act that the vault no longer allows.
    Judging,
    /// The body refused, or what it answered failed the checks after it.
    Body,
    /// The write: the power ended (GA-2) or the batch is stale (GA-6).
    Write,
}

opened! {
/// One act, whoever started it: a host's call, a due job (`Origin::Job`, from `tick`), a call of
/// one pack's body into another pack's verb (`Origin::Nested`).
pub fn run(gate: &mut Gate, req: CallReq, origin: Origin, times: Times) -> CallAnswer {
    run_step(gate, req, origin, times).0
}
}

/// [`run`] for an act that is a step of a try (`tick`'s firing of a due job): the answer, and what
/// the body said its try was asked to read (`core_pack_api::Answer::asked`), which the tick hands
/// to Run at the try's close (`core_run::close_read`). Nothing unless the act was applied by this
/// call: a refused or held act, and a repeat of an act that landed before, tell nothing, and a
/// missing row of read coverage means "not known".
pub(crate) fn run_step(
    gate: &mut Gate,
    req: CallReq,
    origin: Origin,
    times: Times,
) -> (CallAnswer, Vec<AskedToRead>) {
    // A copy this act reads and hashes good is marked read good at the act's moment: the Store reads no clock.
    gate.store.reads_at(times.recording);
    let mut asked = Vec::new();
    let answer = match origin {
        Origin::HeldResume(held) => return resume_held_step(gate, held, Vec::new(), times),
        origin => {
            let (again, from) = (req.clone(), origin.clone());
            match admit(gate, req, origin, FirstProof::default(), times) {
                Ok(flight) => through_the_door(gate, flight, times, &mut asked),
                // A repeat of a hand-over whose offer's commit did not land: that word is committed now, as after the first
                // commit, and only then is the image handed. The refusal's word only starts it: `offer_leaves_again`
                // judges the origin, the actor and the record's state itself.
                Err(Turned {
                    answer: CallAnswer::Refused { refusal, .. },
                    ..
                }) if refusal.word == hands::OFFER_NOT_LEFT => {
                    hands::offer_leaves_again(gate, &again, &from, times).unwrap_or_else(unstored)
                }
                // q58: the same call told again by its own caller (the repeat matched the request, so the same
                // actor) while its held act's ask holds a go is the approved act: it goes on in THIS run, where the
                // caller's own device can be asked to sign it, and lands once, spending the yes.
                Err(Turned {
                    answer: CallAnswer::Held { held, .. },
                    ..
                }) if matches!(from, Origin::Host) && yes_holds_for(gate, held, times) => {
                    return resume_held_step(gate, held, Vec::new(), times);
                }
                Err(turned) => turned.answer,
            }
        }
    };
    (answer, asked)
}

/// [`run`] for a body's call of another verb (`nested::GateCalls`): `of_first` is what the first caller's proof of
/// the outer act hands on (its grade; a sign-in alone), which the inner act's actor carries
/// (`judge::ProvedActor::carrying`).
// TRIAL[join-carried-owner-grade]: the grade travels beside `Origin::Nested`, which names the holders on the way only; it is a field of that origin once the seam of origins is changed.
/// `from_outer`: what the inner act carries of the act whose body called it ([`FromOuter`]).
/// The second value: the inner act was applied before and its first answer is not at hand, with why; the body that
/// called is told so (`core_pack_api::InnerCall::DoneNotAtHand`) and not handed empty bytes.
/// The third value: what the inner act read, when it answered with bytes ([`InnerRead`]).
pub(crate) fn run_nested(
    gate: &mut Gate,
    req: CallReq,
    origin: Origin,
    of_first: FirstProof,
    from_outer: FromOuter,
    times: Times,
) -> (CallAnswer, Option<AnswerNotAtHand>, Option<InnerRead>) {
    if gate.nested >= nested::MAX_NESTED {
        return (
            unstored(Refusal::new(
                words::NESTED_TOO_DEEP,
                format!(
                    "a call of {} would be more than {} calls inside calls",
                    req.verb,
                    nested::MAX_NESTED
                ),
            )),
            None,
            None,
        );
    }
    gate.nested += 1;
    gate.read_inside = None;
    let call = req.call;
    let answer = match admit_with_outer(gate, req, origin, of_first, None, from_outer, times) {
        Ok(flight) => (through_the_door(gate, flight, times, &mut Vec::new()), None),
        Err(turned) => {
            // A repeat of an applied inner act whose kept answer is at hand: it was made from the rows its measurement
            // recorded, each judged served and proved again just now (`kept_answer_now`).
            // The sources are those today's view proved of the recorded rows it gives: the outer act binds its audience
            // over them as when the inner act ran inside it (a row an act further out was served is bound by that act).
            if matches!(turned.answer, CallAnswer::Done { .. }) && turned.not_at_hand.is_none() {
                let served = read_measurement(&gate.store.snapshot(), &call)
                    .map(|m| m.served)
                    .unwrap_or_default();
                gate.read_inside = Some(InnerRead {
                    served,
                    sources: turned
                        .sources
                        .unwrap_or(core_scope::reader::Sources::Proved(Vec::new())),
                    read_bytes: false,
                    floor: None,
                    held_from_helper: false,
                });
            }
            (turned.answer, turned.not_at_hand)
        }
    };
    gate.nested -= 1;
    (answer.0, answer.1, gate.read_inside.take())
}

struct NestedOutcome {
    answer: CallAnswer,
    not_at_hand: Option<AnswerNotAtHand>,
    read_inside: Option<InnerRead>,
}

#[inline(never)]
fn nested_too_deep(verb: &Name) -> Box<NestedOutcome> {
    Box::new(NestedOutcome {
        answer: unstored(Refusal::new(
            words::NESTED_TOO_DEEP,
            format!(
                "a call of {} would be more than {} calls inside calls",
                verb,
                nested::MAX_NESTED
            ),
        )),
        not_at_hand: None,
        read_inside: None,
    })
}

#[inline(never)]
fn box_nested_outcome(answer: CallAnswer) -> Box<NestedOutcome> {
    Box::new(NestedOutcome {
        answer,
        not_at_hand: None,
        read_inside: None,
    })
}

#[inline(never)]
fn admit_nested(
    gate: &mut Gate,
    call: CallId,
    prepared: Box<nested::PreparedNested>,
    times: Times,
) -> Result<Box<Flight>, Box<NestedOutcome>> {
    let nested::PreparedNested {
        req,
        origin,
        of_first,
        from_outer,
    } = *prepared;
    match admit_with_outer(gate, req, origin, of_first, None, from_outer, times) {
        Ok(flight) => Ok(Box::new(flight)),
        Err(turned) => {
            if matches!(turned.answer, CallAnswer::Done { .. }) && turned.not_at_hand.is_none() {
                let served = read_measurement(&gate.store.snapshot(), &call)
                    .map(|m| m.served)
                    .unwrap_or_default();
                gate.read_inside = Some(InnerRead {
                    served,
                    sources: turned
                        .sources
                        .unwrap_or(core_scope::reader::Sources::Proved(Vec::new())),
                    read_bytes: false,
                    floor: None,
                    held_from_helper: false,
                });
            }
            Err(Box::new(NestedOutcome {
                answer: turned.answer,
                not_at_hand: turned.not_at_hand,
                read_inside: None,
            }))
        }
    }
}

#[inline(never)]
fn run_nested_boxed(
    gate: &mut Gate,
    call: CallId,
    mut prepared: Box<nested::PreparedNested>,
    times: Times,
) -> Box<NestedOutcome> {
    if gate.nested >= nested::MAX_NESTED {
        return nested_too_deep(&prepared.req.verb);
    }
    prepared
        .from_outer
        .contributors
        .merge_from(&run_cut::active_contributors_snapshot());
    gate.nested += 1;
    gate.read_inside = None;
    let mut out = match admit_nested(gate, call, prepared, times) {
        Ok(flight) => {
            if gate.read_only_eval {
                box_nested_outcome(subscription::run_nested_read_only(gate, flight, times))
            } else {
                let mut asked = Vec::new();
                box_nested_outcome(through_the_door_boxed(gate, flight, times, &mut asked))
            }
        }
        Err(out) => out,
    };
    gate.nested -= 1;
    out.read_inside = gate.read_inside.take();
    out
}

/// A proved act that is no repeat passes the door of a secret's value (card T27) before it is
/// judged: from here on its input names a deposit and holds no byte of the value.
fn through_the_door(
    gate: &mut Gate,
    f: Flight,
    times: Times,
    asked: &mut Vec<AskedToRead>,
) -> CallAnswer {
    through_the_door_boxed(gate, Box::new(f), times, asked)
}

#[inline(never)]
fn through_the_door_boxed(
    gate: &mut Gate,
    mut f: Box<Flight>,
    times: Times,
    asked: &mut Vec<AskedToRead>,
) -> CallAnswer {
    if let VerbBody::Core(_) = &f.row.body {
        match hands::deposit_at_the_door(gate, &f.row.entry.decl.name, &mut f.input) {
            Ok(deposited) => f.from_outer.deposited = DoorDeposit(deposited),
            Err(r) => return refuse(gate, &f, None, r, Stage::Judging, times),
        }
    }
    go_on_boxed(gate, f, times, asked)
}

/// [`run_step`] for the firing of the job that hears (need G2): the commit that applies the entry's batch also
/// writes the told marks of the stretch and moves the pack's cursor past it. A refusal writes neither.
pub(crate) fn run_heard(
    gate: &mut Gate,
    req: CallReq,
    origin: Origin,
    heard: heard::Heard,
    times: Times,
) -> (CallAnswer, Vec<AskedToRead>) {
    let mut asked = Vec::new();
    let answer = match admit(gate, req, origin, FirstProof::default(), times) {
        Ok(flight) => through_the_door(
            gate,
            Flight {
                heard: Some(heard),
                ..flight
            },
            times,
            &mut asked,
        ),
        Err(turned) => turned.answer,
    };
    (answer, asked)
}

/// The narrowed view an act of this request would read through over an already-captured `read`
/// state (so `tick::hear` builds [`HeardRow`] from the exact snapshot and folded state `view`
/// reads over). Nothing is written.
pub(crate) fn own_view_with(
    gate: &Gate,
    read: &ReadState,
    req: CallReq,
    origin: Origin,
) -> Result<crate::view::NarrowedView, Refusal> {
    let flight =
        admit(gate, req, origin, FirstProof::default(), read.times).map_err(
            |turned| match turned.answer {
                CallAnswer::Refused { refusal, .. } => refusal,
                _ => Refusal::new(
                    crate::words::STALE,
                    "the act that hears this stretch was applied before",
                ),
            },
        )?;
    let judged = judge_flight(gate, read, &flight, false)?;
    let active_cut = run_cut::cut_for(read, &flight)?;
    Ok(run_cut::apply_sight(judged.view(read), active_cut.as_ref()))
}

/// [`run`] for an act the tick starts from a marker (an outcome told to its pack, card T12): the commit
/// that ends the act clears `clear` with it, so a stop between the two cannot tell the pack twice. A
/// refusal clears nothing ([`Flight::cleared_by_a_refusal`]): what is owed stays owed.
pub(crate) fn run_clearing(
    gate: &mut Gate,
    req: CallReq,
    origin: Origin,
    clear: Vec<Marker>,
    times: Times,
) -> CallAnswer {
    run_clearing_pack_work(gate, req, origin, clear, times).0
}

/// Like [`run_clearing`], also reporting whether the act's body actually began (so a pack work
/// try's inner `grant.missing_power` refusal is never mistaken for the pack's own Grant ending).
pub(crate) fn run_clearing_pack_work(
    gate: &mut Gate,
    req: CallReq,
    origin: Origin,
    clear: Vec<Marker>,
    times: Times,
) -> (CallAnswer, bool) {
    let began = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let outer = FromOuter {
        body_began: began.clone(),
        ..FromOuter::default()
    };
    let answer =
        match admit_with_outer(gate, req, origin, FirstProof::default(), None, outer, times) {
            Ok(mut flight) => {
                flight.clear = clear;
                through_the_door(gate, flight, times, &mut Vec::new())
            }
            Err(turned) => turned.answer,
        };
    (answer, began.load(std::sync::atomic::Ordering::Relaxed))
}

/// A refusal that writes nothing: no proved actor to name, or nothing changed (GA-3).
fn unstored(refusal: Refusal) -> CallAnswer {
    CallAnswer::Refused {
        refusal,
        receipt: None,
    }
}

/// What the door answers in place of running an act: the whole answer and, for a repeat of an applied act whose
/// first answer is not at hand, why.
#[derive(Debug)]
pub(crate) struct Turned {
    pub(crate) answer: CallAnswer,
    pub(crate) not_at_hand: Option<AnswerNotAtHand>,
    /// For a repeat of an applied act whose kept answer is at hand: what today's view proved of the sources of the
    /// rows that answer was made from. A body that finds its inner act done is handed them with the bytes.
    pub(crate) sources: Option<core_scope::reader::Sources>,
}

impl From<CallAnswer> for Turned {
    fn from(answer: CallAnswer) -> Turned {
        Turned {
            answer,
            not_at_hand: None,
            sources: None,
        }
    }
}

/// The verb, the proof, the repeat. An `Err` is the whole answer. `of_first`: for a body's call, what its first
/// caller's proof of the outer act hands on; read for no other origin.
fn admit(
    gate: &Gate,
    req: CallReq,
    origin: Origin,
    of_first: FirstProof,
    times: Times,
) -> Result<Flight, Turned> {
    admit_with(gate, req, origin, of_first, None, times)
}

fn admit_with(
    gate: &Gate,
    req: CallReq,
    origin: Origin,
    of_first: FirstProof,
    bound: Option<&BoundKey>,
    times: Times,
) -> Result<Flight, Turned> {
    admit_with_outer(
        gate,
        req,
        origin,
        of_first,
        bound,
        FromOuter::default(),
        times,
    )
}

fn admit_with_outer(
    gate: &Gate,
    req: CallReq,
    origin: Origin,
    of_first: FirstProof,
    bound: Option<&BoundKey>,
    from_outer: FromOuter,
    times: Times,
) -> Result<Flight, Turned> {
    let read = gate.read_state(times);
    crate::meter::at_entry(Some(gate), &read.snapshot, req.call).map_err(unstored)?;
    let flight =
        flight_of_with_outer(gate, &read, req, origin, of_first, bound, from_outer, times)?;
    if let Some(kept) = commit::find_call(&read.snapshot, &flight.call) {
        return Err(repeat(gate, &read, &kept, &flight));
    }
    admit_fresh(&read, flight)
}

fn admit_fresh(read: &ReadState, flight: Flight) -> Result<Flight, Turned> {
    if read
        .snapshot
        .get(&crate::budget::blocked_key(flight.call))
        .is_some()
    {
        return Err(unstored(crate::budget::refused()).into());
    }
    if let Some(ended) = held::read_named_refusal(&read.snapshot, &flight.call) {
        if ended.request != flight.request {
            return Err(unstored(Refusal::new(
                crate::words::CALL_ID_REUSED,
                "the call id was used for another request",
            ))
            .into());
        }
        return Err(unstored(Refusal::new(ended.word, ended.why)).into());
    }
    crate::effect::paid_read_admit(
        &read.snapshot,
        &flight.call,
        &flight.row.entry.decl.name,
        flight.actor.holder(),
        flight.for_whom.unwrap_or_else(|| flight.actor.holder()),
        flight.place,
        flight.request,
    )
    .map_err(unstored)?;
    Ok(flight)
}

/// Need MR-9 of the fan-out: the kept answer of the fill that stands at the slot `req.call` names, judged as a repeat
/// of that fill is judged (`kept_answer_now`: the caller judged again, every row the fill was served given by today's
/// view, every source proved), for the request the fill was STARTED with: `req.input` is not compared with it, so a
/// body whose request would read otherwise now (a row it was made from changed in the hold) is handed the answer of
/// its own fill. It starts nothing, writes nothing and runs no entry. `Withheld` for anything else.
pub(crate) fn kept_fill_now_with(
    gate: &Gate,
    req: CallReq,
    origin: Origin,
    of_first: FirstProof,
    from_outer: FromOuter,
    times: Times,
) -> Result<(Vec<u8>, InnerRead), AnswerNotAtHand> {
    let read = gate.read_state(times);
    let call = req.call;
    let flight = flight_of_with_outer(gate, &read, req, origin, of_first, None, from_outer, times)
        .map_err(|_| AnswerNotAtHand::Withheld)?;
    let kept = commit::find_call(&read.snapshot, &call)
        .filter(|kept| {
            !matches!(
                kept.end,
                ReceiptEnd::Held | ReceiptEnd::Refused | ReceiptEnd::Dropped
            )
        })
        .ok_or(AnswerNotAtHand::Withheld)?;
    let (answer, sources) = kept_answer_now(gate, &read, &kept, &flight)?;
    let served = read_measurement(&read.snapshot, &call)
        .map(|m| m.served)
        .unwrap_or_default();
    Ok((
        answer,
        InnerRead {
            served,
            sources,
            read_bytes: false,
            floor: None,
            held_from_helper: false,
        },
    ))
}

/// Judge the original host request without running a body, spending a proof, or opening an ask.
pub(crate) fn for_meter(
    gate: &Gate,
    read: &ReadState,
    req: &CallReq,
    times: Times,
) -> Result<(ActHeader, Id, Judged), Refusal> {
    use crate::meter::conflict;
    if commit::find_call(&read.snapshot, &req.call).is_some() {
        return Err(conflict());
    }
    let f = flight_of(
        gate,
        read,
        req.clone(),
        Origin::Host,
        FirstProof::default(),
        times,
    )
    .map_err(|turned| match turned.answer {
        CallAnswer::Refused { refusal, .. } => refusal,
        _ => conflict(),
    })?;
    if let Some(err) = &f.from_outer.launch_cut_err {
        return Err(err.clone());
    }
    let judged = judge_flight(gate, read, &f, false)?;
    readable_draw(&f, &judged)?;
    if !judged.verb.is_write() {
        return Err(conflict());
    }
    Ok((
        f.header(judged.input.place, judged.under()),
        f.request,
        judged,
    ))
}

/// The flight of a call: the verb, the proof, the request; whether the call was made before is [`admit`]'s.
fn flight_of(
    gate: &Gate,
    read: &ReadState,
    req: CallReq,
    origin: Origin,
    of_first: FirstProof,
    times: Times,
) -> Result<Flight, Turned> {
    flight_of_with(gate, read, req, origin, of_first, None, times)
}

fn flight_of_with(
    gate: &Gate,
    read: &ReadState,
    req: CallReq,
    origin: Origin,
    of_first: FirstProof,
    bound: Option<&BoundKey>,
    times: Times,
) -> Result<Flight, Turned> {
    flight_of_with_outer(
        gate,
        read,
        req,
        origin,
        of_first,
        bound,
        FromOuter::default(),
        times,
    )
}

#[allow(clippy::too_many_arguments)]
fn flight_of_with_outer(
    gate: &dyn Authority,
    read: &ReadState,
    mut req: CallReq,
    origin: Origin,
    of_first: FirstProof,
    bound: Option<&BoundKey>,
    mut from_outer: FromOuter,
    times: Times,
) -> Result<Flight, Turned> {
    let returns = matches!(origin, Origin::Host) && req.verb == RETURN_DELETED;
    vault_serves_verb(read, returns).map_err(unstored)?;
    if let Origin::Job { job, .. } = &origin {
        // A due job's body is the pack's `CompiledBody::call` with the JOB's name (`tick`),
        // or the verb its declaration calls (need G22).
        req.verb = read
            .tables
            .jobs
            .get(job)
            .map_or_else(|| job.clone(), |d| d.verb_called().clone());
    }
    let Some(row) = read.verbs.get(&req.verb).cloned() else {
        if let Origin::Job { pack, job, .. } = &origin {
            return Err(unstored(job_not_a_verb(pack, job)).into());
        }
        let why = format!("no verb {} is in the table of verbs", req.verb);
        return Err(unstored(Refusal::new(crate::words::NO_SUCH_VERB, why)).into());
    };
    if let Origin::Job { pack, job, .. } = &origin {
        job_is_the_packs(read, &row, pack, job).map_err(unstored)?;
    }
    let work_entry = read
        .tables
        .work
        .get(&req.verb)
        .is_some_and(|(owner, _)| owner == &row.owner);
    let hearing = heard::is_hearing(&read.tables, &origin);
    // A core-offered port's filler entry is reached only by the core's own asker (`Origin::Asked`), never by
    // another pack's nested port call.
    if matches!(
        &origin,
        Origin::Nested { fills: Some(fill), .. }
            if read.tables.ports.owner_of(&fill.line.port) == Some(&core_pack::CORE)
    ) {
        return Err(unstored(Refusal::new(
            crate::words::NO_SUCH_VERB,
            format!("{} is an entry only the core calls", row.entry.decl.name),
        ))
        .into());
    }
    callers_admit_at(&row.entry.decl, &row.owner, &origin, hearing, work_entry)
        .map_err(unstored)?;
    let actor = prove_flight_actor(
        gate,
        read,
        &req,
        &origin,
        of_first,
        bound,
        from_outer.frozen_run_bound.as_ref(),
        times,
    )
    .map_err(unstored)?;
    if matches!(origin, Origin::Host) && from_outer.peer_auth.is_none() {
        from_outer.peer_auth = Some(match bound {
            Some(bound) => bound.handshake().clone(),
            None => {
                let asked = gate.asked_at().filter(|(call, _)| *call == req.call);
                let at = asked.map_or(times, |(_, at)| Times {
                    authority: at,
                    ..times
                });
                (
                    challenge(&read.folded, read.machine, req.call, at),
                    req.presented.clone(),
                )
            }
        });
    }
    let request = commit::request_digest(&req, &actor.holder());
    match run_cut::consume_launch_cut(read, &mut req, &origin, &actor, &row) {
        Ok(Some(cut)) => {
            from_outer.unwrapped_request = Some(commit::request_digest(&req, &actor.holder()));
            from_outer.launch_cut = Some(cut);
        }
        Ok(None) => {}
        Err(refusal) => from_outer.launch_cut_err = Some(refusal),
    }
    let flight = Flight {
        call: req.call,
        row,
        origin,
        actor,
        request,
        input: req.input,
        place: req.place,
        for_whom: req.for_whom,
        resumed: None,
        hold: None,
        clear: Vec::new(),
        waited: None,
        notes: Vec::new(),
        from_outer,
        heard: None,
        hooks_floor: None,
    };
    Ok(flight)
}

#[allow(clippy::too_many_arguments)]
fn prove_flight_actor(
    gate: &dyn Authority,
    read: &ReadState,
    req: &CallReq,
    origin: &Origin,
    of_first: FirstProof,
    bound: Option<&BoundKey>,
    frozen_run_bound: Option<&run_proposal::RunBoundMeta>,
    times: Times,
) -> Result<ProvedActor, Refusal> {
    if let Some(bound) = bound {
        if !matches!(origin, Origin::Host) {
            return Err(Refusal::new(
                core_people::words::BAD_PROOF,
                "a bound connection key may only be used for host calls",
            ));
        }
        return bound.resolve_for(gate, read);
    }
    // The proof of a host's call is over the challenge handed out for it, which may be older
    // than the dispatch (`Gate::call_asked_at`); nothing but the proof reads that moment.
    let asked = gate
        .asked_at()
        .filter(|(call, _)| *call == req.call && matches!(origin, Origin::Host));
    let at = asked.map_or(times, |(_, at)| Times {
        authority: at,
        ..times
    });
    let challenge = challenge(&read.folded, read.machine, req.call, at);
    match origin {
        // The core's own job acts as this machine (tick-2); the core declares no job that is a
        // verb today, so this is reached by no job `tick` fires.
        Origin::Job { pack, .. } if *pack == core_pack::CORE => {
            Ok(ProvedActor::Machine(MachineId(read.machine)))
        }
        // `req.presented` is not read for a job: the pack acts under its own Grant (tick-8).
        // Need G34: a forward, and every act under it, keeps what the session proved: `of_first`
        // never puts owner grade back or clears the sign-in mark on it (DESIGN-READING line 5).
        Origin::Nested {
            outer,
            chain,
            carried: Some(carried),
            ..
        } if *outer != carried.step && frozen_run_bound.is_some() => {
            let bound = frozen_run_bound.expect("checked is_some");
            run_proposal::prove_nested_under_resumed(read, bound, carried, *outer, chain, &req.verb)
        }
        Origin::Nested {
            carried: Some(_), ..
        } => judge::prove_actor(read, req, origin, &challenge),
        _ => {
            judge::prove_actor(read, req, origin, &challenge).map(|actor| actor.carrying(of_first))
        }
    }
}

/// VA4: a deleted, gone or erased vault serves no act, and an end row that does not read fails
/// closed; while an end waits or is held the vault still serves. Asked before the verb is looked up.
fn vault_serves(read: &ReadState) -> Result<(), Refusal> {
    vault_serves_verb(read, false)
}

/// The verb that returns a deleted vault (VA-13: "a deleted vault is returned by a restore while its backups are
/// kept"; Vault's move is `core_vault::end::return_deleted`): the one verb a deleted vault serves, to a host's call.
// TRIAL[join-vault-return-verb]: the core declares no verb of this name yet (no body calls Vault's `return_deleted`); the door lets the name past the vault's end, and the table of verbs answers "no such verb" until the body is built.
pub(crate) const RETURN_DELETED: Name = Name::new("vault.return_deleted");

/// [`vault_serves`] at the door of a call. `returns`: the call is the one that returns a deleted vault
/// ([`RETURN_DELETED`]); it passes a vault that is deleted, and only that: a vault gone or erased is returned by
/// nothing, and an end row that does not read still fails closed. Every other verb is refused as before.
fn vault_serves_verb(read: &ReadState, returns: bool) -> Result<(), Refusal> {
    let end = core_vault::end::read_end(&read.snapshot)?;
    if returns
        && end
            .as_ref()
            .is_some_and(|e| e.state == core_vault::life::EndState::Deleted)
    {
        return Ok(());
    }
    core_vault::end::serves(end.as_ref())
}

/// A job whose name is no verb of its pack.
// TRIAL[gate-j1-1]: a `JobDecl` names no power, no class, no effects and no input form, so a firing cannot be judged by the job alone; built: the job is judged and run as the verb of the same name its pack declares (Muse C.3 step 6, "call for the job verb"), and a job with no such verb is refused.
fn job_not_a_verb(pack: &Name, job: &Name) -> Refusal {
    Refusal::new(
        words::JOB_NOT_A_VERB,
        format!(
            "the job {job} of {pack} is judged as the pack's verb of the same name, and the table of verbs holds none (a job declares no power, class or effect of its own)"
        ),
    )
}

/// A due job is the named pack's own: it declares the job, and the verb of that name is its, or the job declares the
/// call of this verb (need G22).
fn job_is_the_packs(
    read: &ReadState,
    row: &VerbRow,
    pack: &Name,
    job: &Name,
) -> Result<(), Refusal> {
    let declared = read.tables.jobs.declared(job).filter(|d| &d.owner == pack);
    let calls_it = declared
        .is_some_and(|d| d.what.action.is_some() && d.what.verb_called() == &row.entry.decl.name);
    if declared.is_none() || (&row.owner != pack && !calls_it) {
        return Err(Refusal::new(
            words::JOB_NOT_THE_PACKS,
            format!("{pack} does not declare both a job and a verb named {job}"),
        ));
    }
    Ok(())
}

opened! {
/// GA-3: the same request again gives the first answer and writes nothing (a held act or an
/// intent gives its stage); the same id with another request is refused. A refusal is never kept,
/// so a refused request finds no key and runs again.
/// Card T12, the one check of who may call a verb, for a fresh call and for a held or waiting act that is resumed:
/// an entry that hears the outcome of an effect outside is called by the core alone; to every caller it is no
/// verb, whatever power the caller holds. The core's own delivery (`tick`, the mark `gate.outcome_owed`) is the
/// one origin that reaches it.
/// Need G1: an entry that fills a port operation is reached by the Gate's port call of exactly that operation
/// (`Origin::Nested::fills`, which only `nested::GateCalls` makes after the caller's verb was found to declare the
/// operation) and by nothing else: not by its name from a host, a job or a body's `call_verb`, and not by the
/// telling of an outcome. A verb that fills nothing is not reached by a port call.
pub fn callers_admit(verb: &core_pack_api::VerbDecl, owner: &Name, origin: &Origin) -> Result<(), Refusal> {
    callers_admit_at(verb, owner, origin, false, false)
}
}

/// [`callers_admit`] at the door of a fresh call. Need G2, `hearing`: the origin is the firing of the pack's job
/// that hears (`heard::is_hearing`), which is the one origin that reaches the entry of that job; the entry is no
/// verb to a host, a body, another job or a telling of an outcome, and a held or waiting act never is one.
/// `work_entry`: the verb is the entry of a kind of work that is declared in force (need G4).
fn callers_admit_at(
    verb: &core_pack_api::VerbDecl,
    owner: &Name,
    origin: &Origin,
    hearing: bool,
    work_entry: bool,
) -> Result<(), Refusal> {
    let core_only =
        matches!(verb.callers, core_pack_api::Callers::CoreOnly) || verb.fills.is_some();
    let admitted = match origin {
        Origin::Job { pack, .. } if hearing => core_only && verb.fills.is_none() && pack == owner,
        Origin::Outcome { pack } => core_only && verb.fills.is_none() && pack == owner,
        // Need G4: a try reaches the entry of a kind of work its own pack declared, and nothing else.
        Origin::Work { pack, .. } => {
            core_only && verb.fills.is_none() && pack == owner && work_entry
        }
        Origin::Nested {
            fills: Some(fill), ..
        } => verb.fills.as_ref() == Some(&fill.line),
        // Objective 52: the core's ask of a port it offers reaches the one entry of that pack that fills the line.
        Origin::Asked { pack, line } => pack == owner && verb.fills.as_ref() == Some(line),
        _ => !core_only,
    };
    if !admitted {
        return Err(Refusal::new(
            crate::words::NO_SUCH_VERB,
            format!("{} is an entry only the core calls", verb.name),
        ));
    }
    Ok(())
}

// CHOICE[C33]: a repeat of an applied act gets its first answer; a refusal is not kept as an answer.
fn repeat(gate: &Gate, read: &ReadState, kept: &KeptCall, f: &Flight) -> Turned {
    if kept.request != f.request {
        return unstored(Refusal::new(
            crate::words::CALL_ID_REUSED,
            "the call id was used for another request",
        ))
        .into();
    }
    let Some(receipt) = commit::read_receipt(&read.snapshot, &kept.receipt) else {
        return unstored(Refusal::new(
            words::KEPT_RECEIPT_MISSING,
            "the first answer's receipt is not on this machine",
        ))
        .into();
    };
    // Card T26: the image a hand-over sealed is kept in a row of its call; a repeat hands it again only to a host, only
    // to the actor the kept receipt names, and only once the old home's word that the offer left has landed
    // (`run_step` commits that word first when the first call's offer did not land).
    if let Some(image) = hands::sealed_image(&read.snapshot, kept.call) {
        if !matches!(f.origin, Origin::Host) || f.actor.holder() != receipt.actor {
            return unstored(Refusal::new(crate::words::NOT_AVAILABLE_HERE, "a hand-over's sealed image is handed again to the host, for the actor of the first call, alone")).into();
        }
        return match hands::offer_left_with(&read.snapshot, &image) {
            Some(true) => CallAnswer::Done { output: image, receipt }.into(),
            _ => unstored(Refusal::new(hands::OFFER_NOT_LEFT, "the old home's word that the offer leaves has not landed: the image is not handed before it")).into(),
        };
    }
    match kept.end {
        ReceiptEnd::IntentWritten
            if read_waiting(
                &read.snapshot,
                &crate::effect::IntentKey {
                    call: kept.call,
                    number: 0,
                }
                .awaited(),
            )
            .is_some() =>
        {
            CallAnswer::Held {
                held: judge::held_of(kept.call),
                receipt,
            }
            .into()
        }
        ReceiptEnd::Held => CallAnswer::Held {
            held: judge::held_of(kept.call),
            receipt,
        }
        .into(),
        // TEAM-27: a held act that ended undone keeps that end on its key: refused once its ask
        // was answered, or dropped when its ask ended without a yes (denied, let go by silence,
        // withdrawn, replaced, its pack switched off). The same request told again is told how
        // it ended, by the word of the receipt that closed it, and asks nobody again.
        ReceiptEnd::Refused | ReceiptEnd::Dropped => {
            let word = receipt.word.clone().unwrap_or(words::KEPT_RECEIPT_MISSING);
            let why = format!(
                "this call's act was held and ended without being done ({word}); the same request \
                 told again is told that end (call it under a new id to ask again)"
            );
            let refusal = closed_write::retold(&receipt.verb, Refusal::new(word, why));
            CallAnswer::Refused {
                refusal,
                receipt: Some(receipt),
            }
            .into()
        }
        // CHOICE[C74]: a verb whose answer is not kept gives an empty output on a repeat; so does a
        // kept answer the caller may not read today. A body that called the act is told which of the two it is.
        _ => match kept_answer_now(gate, read, kept, f) {
            Ok((output, sources)) => Turned {
                not_at_hand: None,
                sources: Some(sources),
                answer: CallAnswer::Done { output, receipt },
            },
            Err(why) => Turned {
                not_at_hand: Some(why),
                sources: None,
                answer: CallAnswer::Done {
                    output: Vec::new(),
                    receipt,
                },
            },
        },
    }
}

/// Re-judging view for a non-Memory core plain row recorded by a nested core verb inside a
/// non-core pack act: matches the outer act's exact readers, audience, holders on the way, and
/// active run cut, with `core_rows_seen_by_every_reader()` enabled.
fn inner_core_view(
    read: &ReadState,
    judged: &Judged,
    active_cut: Option<&run_cut::ActiveCut>,
) -> crate::view::NarrowedView {
    let mut readers = judged.readers.iter().cloned();
    let caller = readers.next().unwrap_or_else(|| {
        crate::view::Reader::Value(core_scope::ScopeValue::nothing(
            judged.actor.holder().id,
            judged.times.authority,
        ))
    });
    let mut others: Vec<crate::view::Reader> = readers.collect();
    others.extend(judged.audience.readers.iter().cloned());
    let judges: Vec<bool> = judged
        .power
        .holders
        .iter()
        .map(|holder| holder.kind != core_decls::grant::HolderKind::Pack)
        .collect();
    let packs: Vec<bool> = judged
        .power
        .holders
        .iter()
        .map(|holder| holder.kind == core_decls::grant::HolderKind::Pack)
        .collect();
    let view = crate::view::NarrowedView::new(read, crate::view::BodyOf::Core, caller, others)
        .judging_writes_by(&judges)
        .with_packs_on_the_way(&packs)
        .core_rows_seen_by_every_reader();
    run_cut::apply_sight(view, active_cut)
}

/// SC17: a kept answer is one output, given again only when the caller may read, NOW, every row the
/// act's view served and every source of each; else it is withheld whole. The rows are the keys the
/// act's measurement row recorded; the reader is the caller judged again on today's state (a caller
/// whose power ended reads nothing); each row is read again through today's narrowed view, so a row
/// erased, moved out of the caller's sight or left with an unproved source withholds the answer.
/// An act with no such record was served no row: its answer was made from its input alone. A recorded row today's
/// view does not give that an act further out was served (`Origin::Nested::read`) is judged as that outer read.
/// With the answer: what today's view proved of the sources of the recorded rows it gives (for an act that read none: nothing).
fn kept_answer_now(
    gate: &Gate,
    read: &ReadState,
    kept: &KeptCall,
    f: &Flight,
) -> Result<(Vec<u8>, core_scope::reader::Sources), AnswerNotAtHand> {
    use core_scope::reader::{Asked, Sources, kept_result};
    let withheld = AnswerNotAtHand::Withheld;
    let answer = kept.answer.clone().ok_or(AnswerNotAtHand::NotKept)?;
    let target_judged = owner_access::kept_opening_stands(gate, read, kept, f)?;
    let active_cut = run_cut::cut_for(read, f).map_err(|_| withheld)?;
    let recorded = read_measurement(&read.snapshot, &kept.call)
        .map(|m| m.served)
        .unwrap_or_default();
    if recorded.is_empty() {
        if active_cut.is_some() && target_judged.is_none() {
            let _ = judge_flight(gate, read, f, false).map_err(|_| withheld)?;
        }
        return Ok((answer, Sources::Proved(Vec::new())));
    }
    // PERSONBAND-OWNER-READ: no kept answer is served over a HELD row (a row its holders read, or a side or document
    // row of one): its giving would pass no judge of today. The caller is told the answer is not kept, and reads the
    // row again by a read the Gate judges.
    if recorded
        .iter()
        .any(|key| core_memory::is_held(&read.snapshot, &core_memory::row_named_by(key)))
    {
        return Err(AnswerNotAtHand::NotKept);
    }
    let judged = match target_judged {
        Some(judged) => judged,
        None => judge_flight(gate, read, f, false).map_err(|_| withheld)?,
    };
    let view = run_cut::apply_sight(judged.view(read), active_cut.as_ref());
    // A row Memory keeps must be given by today's view. Any other recorded row is a plain row: this act's own, or
    // one an INNER act read in its own pack's tables, which this act's view never gives. Today's view is asked
    // first, so a row it gives is proved and its sources counted as when the act ran. A row it does not give that
    // an act FURTHER OUT was served reaches this act through its request (`Origin::Nested::read`, need MR13C-1):
    // the view that served it is that act's, so it is judged as that read is, neither erased nor redacted since
    // (`held::read_stands`); its sources are the outer act's, bound by that act. A non-Memory plain row owned by
    // the core in its declared core table (from a nested core read by a non-core pack verb) is re-judged through
    // a `BodyOf::Core` view with `core_rows_seen_by_every_reader()` and the active run cut. A non-Memory plain row
    // owned by another non-core pack in that pack's own table is re-judged through that pack's view for this act's
    // exact readers, audience, and active run cut.
    let above: Vec<&RowKey> = match &f.origin {
        Origin::Nested { read: rows, .. } => rows
            .iter()
            .filter(|(key, revision)| {
                held::read_stands(&read.snapshot, key, revision)
                    && (active_cut.is_none()
                        || read
                            .snapshot
                            .get(key)
                            .is_some_and(|row| view.run_sight_admits_row(key, &row)))
            })
            .map(|(key, _)| key)
            .collect(),
        _ => Vec::new(),
    };
    let mut inner_pack_views: std::collections::BTreeMap<Name, crate::view::NarrowedView> =
        std::collections::BTreeMap::new();
    for key in &recorded {
        if view.get(key).is_some() || above.contains(&key) {
            continue;
        }
        if key.table.is_under(&crate::view::MEMORY) {
            return Err(withheld);
        }
        let Some(row) = read.snapshot.get(key) else {
            return Err(withheld);
        };
        let Some(owner) = read.tables.kinds.owner_of(&row.kind) else {
            return Err(withheld);
        };
        if read.tables.verbs.owner_of(&judged.verb.name) == Some(owner) {
            return Err(withheld);
        }
        let inner_view = if owner == &core_pack::CORE {
            let Some(decl) = read.tables.kinds.get(&row.kind) else {
                return Err(withheld);
            };
            if decl.table != key.table {
                return Err(withheld);
            }
            inner_pack_views
                .entry(core_pack::CORE)
                .or_insert_with(|| inner_core_view(read, &judged, active_cut.as_ref()))
        } else {
            if !key.table.is_under(owner) {
                return Err(withheld);
            }
            inner_pack_views.entry(owner.clone()).or_insert_with(|| {
                run_cut::apply_sight(judged.pack_view(read, owner.clone()), active_cut.as_ref())
            })
        };
        if inner_view.get(key).is_none() {
            return Err(withheld);
        }
    }
    let mut sources = view.sources();
    if !inner_pack_views.is_empty() {
        let mut seen_sources: BTreeSet<(Id, Place, core_rows::scope::Moment, u8)> = match &sources {
            Sources::Proved(all) => all
                .iter()
                .filter(|s| s.to.is_none())
                .map(|s| (s.shown.row, s.shown.place, s.shown.written, s.shown.level))
                .collect(),
            Sources::Unproved => BTreeSet::new(),
        };
        for inner_view in inner_pack_views.values() {
            match (&mut sources, inner_view.sources()) {
                (Sources::Proved(all), Sources::Proved(more)) => {
                    for src in more {
                        if src.to.is_none() {
                            if seen_sources.insert((
                                src.shown.row,
                                src.shown.place,
                                src.shown.written,
                                src.shown.level,
                            )) {
                                all.push(src);
                            }
                        } else if !all.contains(&src) {
                            all.push(src);
                        }
                    }
                }
                _ => {
                    sources = Sources::Unproved;
                }
            }
        }
    }
    let proved = matches!(sources, Sources::Proved(_));
    // An inner act's answer goes back to the body that called it (a verb it called, or the filler of a port it
    // called), which runs again after a hold or a stale refusal: that body is handed the inner act's own output, as
    // it was when the act ran, by the rule of the view that served its rows, judged again today. The reader's own
    // sights are not asked a second time: the view serves a pack's body the rows of its own tables whoever calls,
    // and a kept answer made from them would be withheld from every caller that is a pack or holds no read.
    // CHOICE[G1-kept-inner]: an inner act whose verb says its answer is not kept, or whose kept answer the view's rule withholds today, is done and its answer is not at hand: the outer body is told which (`InnerCall::DoneNotAtHand`), never handed empty bytes in its place.
    if matches!(f.origin, Origin::Nested { .. }) {
        return proved.then_some((answer, sources)).ok_or(withheld);
    }
    let mut shown = view.shown();
    if !inner_pack_views.is_empty() {
        let mut seen_shown: BTreeSet<(Id, Place, core_rows::scope::Moment, u8)> = shown
            .iter()
            .map(|s| (s.row, s.place, s.written, s.level))
            .collect();
        for inner_view in inner_pack_views.values() {
            for s in inner_view.shown() {
                if seen_shown.insert((s.row, s.place, s.written, s.level)) {
                    shown.push(s);
                }
            }
        }
    }
    if shown.is_empty() {
        // Every recorded row stood only through `above` (an outer read):
        // neither this act's view nor any inner-pack view served one, so there is no band or place to ask the reader's sights about.
        return proved.then_some((answer, sources)).ok_or(withheld);
    }
    let worlds = shown.iter().map(|s| s.place.world).collect();
    if judged.readers.is_empty() {
        return Err(withheld);
    }
    for reader in judged.readers.iter().chain(&judged.audience.readers) {
        let value = reader.value_over(&worlds);
        let asked = shown.iter().copied().map(|row| Asked {
            row,
            sources: if proved {
                Sources::Proved(Vec::new())
            } else {
                Sources::Unproved
            },
            body: (),
        });
        if kept_result(&value, asked, ()).is_none() {
            return Err(withheld);
        }
    }
    Ok((answer, sources))
}

/// The judgement of one act after its proof: G3's steps (a), (c) to (i) in G3's order, with the
/// hooks' place left between the audience and Check-in. `decide_wait` is false for a resumed act:
/// its wait was settled by the ask it is resumed on.
pub(crate) fn judge_flight(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    decide_wait: bool,
) -> Result<Judged, Refusal> {
    judge_flight_or_shortfall(gate, read, f, decide_wait).map_err(|err| match err {
        required_power::JudgePowerOutcome::Shortfall(sf) => sf.refusal,
        required_power::JudgePowerOutcome::Refused(r) => r,
        required_power::JudgePowerOutcome::Power(_) => unreachable!(),
    })
}

fn judge_flight_base(
    gate: &dyn Authority,
    read: &ReadState,
    f: &Flight,
) -> Result<(Judged, Option<run_cut::ActiveCut>, bool), required_power::JudgePowerOutcome> {
    if let Some(err) = &f.from_outer.launch_cut_err {
        return Err(err.clone().into());
    }
    let active_cut = run_cut::cut_for(read, f)?;
    let verb = f.row.entry.decl.clone();
    if verb.name == crate::core_body::part_a::memory::OPEN_HELD
        && matches!(f.origin, Origin::Nested { .. })
    {
        return Err(Refusal::new(
            core_gate_read::carry::words::DIRECT_ONLY,
            "memory.open_held may only be called directly, never from a nested pack call",
        )
        .into());
    }
    judge::copy_may_act(read, &verb)?;
    let input = judge::read_input(&verb, &f.as_request())?;
    let firing = judge::firing_power(read, &f.origin, &verb, &input.place);
    if let Some(active) = &active_cut {
        run_cut::admit_cut(active, f, &input, firing.as_ref())?;
    }
    // Need G34: the place a forward acts at, read from the bytes the body passed and again after a hook's rewrite
    // (this judgement runs again then), lies inside its session's place; a forward names no payer and no amount.
    if let Origin::Nested {
        carried: Some(carried),
        ..
    } = &f.origin
    {
        if let Some(bound) = &f.from_outer.frozen_run_bound {
            run_proposal::input_bound(read, carried, bound, &input)?;
        } else {
            core_gate_read::carry::input_bound(
                read,
                carried,
                core_run::WorkId(carried.work),
                &input,
            )?;
        }
    }
    let power = match (&firing, &f.origin) {
        (Some(fp), _) => judge::judge_power_under(
            read,
            &verb,
            &fp.power,
            fp.reach.clone(),
            &f.actor,
            f.for_whom,
            &input.place,
        )?,
        // Need G1: the port line lets the holders on the way reach this one entry; its power is the filler's to hold.
        (
            None,
            Origin::Nested {
                fills: Some(fill), ..
            },
        ) => judge::judge_fill_power(
            read,
            &verb,
            judge::pack_holder(&f.row.owner),
            &fill.on_the_way,
            &f.actor,
            f.for_whom,
            &input.place,
        )?,
        (None, _) if f.from_outer.setting_proposal_commit.is_some() => {
            setting_proposal::judge_direct_commit_power(
                read,
                &verb,
                &f.actor,
                f.for_whom,
                &input.place,
            )?
        }
        // Need ROOM-N3 (Design 12:33 + 14:01): a hearing entry calling `scope.read_roster` must
        // declare `scope.read_roster` in its pack declaration (`grant_asked.powers`) so the Owner
        // sees it when accepting the pack; without it, the call is refused `grant.missing_power`.
        (None, Origin::Nested { .. })
            if verb.name == core_pack_api::READ_ROSTER && f.from_outer.heard_rows.is_some() =>
        {
            judge::judge_power_under(
                read,
                &verb,
                &core_pack_api::READ_ROSTER,
                core_grant::Reach::At(input.place),
                &f.actor,
                f.for_whom,
                &input.place,
            )?
        }
        (None, _) => match required_power::judge_power_for_flight(
            gate,
            read,
            f,
            &verb,
            &input,
            active_cut.as_ref(),
        ) {
            required_power::JudgePowerOutcome::Power(power) => power,
            other => return Err(other),
        },
    };
    let for_whom = f.for_whom.unwrap_or_else(|| f.actor.holder());
    let person = Some(for_whom)
        .filter(|h| h.kind == HolderKind::Person)
        .map(|h| h.id);
    let mut settings = judge::settings_in_force(read, &f.row.owner, &power.chain, person)?;
    let persisted_pricing = crate::effect::paid_read_pricing(
        &read.snapshot,
        &f.call,
        &verb.name,
        f.actor.holder(),
        for_whom,
        f.place,
        f.request,
    );
    let mut input_for_money = input.clone();
    if let Some((key, value)) = persisted_pricing {
        settings.insert(key.clone(), value.clone());
        if let Some(m) = input_for_money.money.as_mut()
            && matches!(&m.amount, core_pack_api::Amount::Setting(k) if *k == key)
            && let Some(amount) = value.as_int().and_then(|n| u64::try_from(n).ok())
        {
            m.amount = core_pack_api::Amount::Given(amount);
        }
    }
    // An inner act's view (a fill's, and a verb's that a body called) is narrowed by the outer audience too: its people are kept in the act's origin, and their readers are made again here, on today's state.
    let mut outer_named = match &f.origin {
        Origin::Nested { audience, .. } => audience.clone(),
        _ => Vec::new(),
    };
    if nested::view_read::in_view_read() {
        for named in &input.audience {
            if !outer_named.contains(named) {
                outer_named.push(*named);
            }
        }
    }
    let outer_audience = if outer_named.is_empty() {
        Vec::new()
    } else {
        judge::readers_of(read, &outer_named, &power.role_table, gate.public_places())
    };
    let readers: Vec<crate::view::Reader> = power
        .holders
        .iter()
        .map(|h| judge::scope_of(read, h, &power.role_table))
        .chain(outer_audience)
        .collect();
    // TRIAL[gate-g6-2]: no notion stores the route a call that leaves would take (the world's choice of routes, seam 4), so the audience is bound with no route and `Route::check_all` never runs.
    let audience = judge::audience_and_route(
        read,
        &verb,
        &input,
        &power.role_table,
        None,
        gate.public_places(),
    )?;
    if f.row
        .entry
        .marks
        .contains(&core_pack_api::VerbMark::RequiresReadSight)
    {
        let run_sight = active_cut.as_ref().map(run_cut::ActiveCut::run_sight);
        if !judge::effective_readers_cover_place_under_sight(
            &readers,
            &audience.readers,
            run_sight.as_ref(),
            &input.place,
        ) {
            return Err(Refusal::new(
                core_grant::words::MISSING_POWER,
                "the readers of this act lack read sight at its place",
            )
            .into());
        }
    }
    let money = judge::money(read, &verb, &input_for_money, &f.actor, &power)?;
    if let Origin::Nested {
        carried: Some(carried),
        ..
    } = &f.origin
    {
        if let Some(bound) = &f.from_outer.frozen_run_bound {
            run_proposal::line_bound(read, carried, bound, &money)?;
        } else {
            core_gate_read::carry::line_bound(
                read,
                carried,
                core_run::WorkId(carried.work),
                &money,
            )?;
        }
    }
    // GA-8: a read never waits; Check-in is not asked.
    let mut judged = Judged {
        call: f.call,
        verb,
        owner: f.row.owner.clone(),
        actor: f.actor.clone(),
        for_whom,
        input,
        power,
        settings,
        readers,
        audience,
        wait: Waits::Go(GoBasis::Read),
        money,
        times: read.times,
        seq: read.snapshot.seq(),
    };
    if let Some(active) = &active_cut {
        run_cut::admit_cut_after_power(read, active, f, &judged)?;
    }
    judged.project_fork_choice(read, |view| run_cut::apply_sight(view, active_cut.as_ref()))?;
    Ok((judged, active_cut, firing.is_some()))
}

pub(crate) fn judge_flight_or_shortfall(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    decide_wait: bool,
) -> Result<Judged, required_power::JudgePowerOutcome> {
    let (mut judged, active_cut, firing) = judge_flight_base(gate, read, f)?;
    room_seat::check_in_judge_flight(gate, read, f, &mut judged)?;
    if !judged.verb.is_write() {
        return Ok(judged);
    }
    if judged.verb.name == crate::core_body::part_b::replica_versions::SETTLE_VERSIONS
        && active_cut
            .as_ref()
            .is_none_or(|active| !run_proposal::is_forced_proposal(active, f, &judged))
    {
        judged.wait = Waits::Go(GoBasis::NeverAsk {
            bypassed_by: Vec::new(),
        });
        return Ok(judged);
    }
    judged.wait = if matches!(
        f.origin,
        Origin::Outcome { .. } | Origin::Work { .. } | Origin::Asked { .. }
    ) || heard::is_hearing(&read.tables, &f.origin)
    {
        if active_cut
            .as_ref()
            .is_some_and(|active| run_proposal::is_forced_proposal(active, f, &judged))
        {
            return Err(run_cut::run_narrowed().into());
        }
        outcome_is_told(gate, read, f, &judged)?
    } else if decide_wait {
        let mut facts = act_facts(gate, read, f, &judged)?;
        // Card T13, ruling B50 ("Where a standing Grant covers it, it acts at once"): a firing of a pack's own job,
        // or a fill or plain nested call made inside a pack's own no-ask work under the pack's own Grant, is the
        // pack's act under its own standing Grant. Check-in decides: for reversible work (no guarded effect, not
        // one-way) its mode starts at never-ask, and a row of the Owner's still holds the act. Pack-declared guarded
        // effects (`EffectDecl::guarded`) are excluded here because Check-in knows core guarded effects alone
        // (checkin-14), mirroring `judge::wait_facts_reaching`.
        facts.standing_grant = is_a_packs_own_work(f, firing)
            && pack_standing_grant_covers(read, &facts.act, &facts.actor);
        if let Some(active) = &active_cut {
            facts.run_proposal = run_proposal::is_forced_proposal(active, f, &judged);
            facts.never_answers = run_proposal::never_answers(read, active);
        }
        let outcome_standing_bookkeeping = f.from_outer.in_outcome
            && facts.standing_grant
            && f.heard.is_none()
            && f.from_outer.heard_rows.is_none();
        let human_owner_direct = is_human_owner_direct_act(read, f, &facts, active_cut.as_ref());
        let contributors = if outcome_standing_bookkeeping {
            Vec::new()
        } else {
            let mut contrib_ledger = f.from_outer.contributors.clone();
            if let Some(active) = &active_cut {
                contrib_ledger.merge_from(&active.record.contributors);
            }
            contrib_ledger.merge_from(&run_cut::active_contributors_snapshot());
            if let Some(heard_rows) = f.effective_heard_rows() {
                for h in heard_rows {
                    let p = core_people::PersonId(h.writer);
                    contrib_ledger.record_admissible(
                        h.writer,
                        core_checkin::ContributorKind::TurnAuthor,
                        Some(h.basis),
                        read.folded.people.is_in(&p),
                    );
                }
            }
            if let Origin::Nested {
                read: served_rows, ..
            } = &f.origin
            {
                run_cut::collect_row_contributors(read, served_rows, &mut contrib_ledger);
            }
            let contrib_pairs: Vec<(core_people::PersonId, core_checkin::ContributorKind)> =
                contrib_ledger
                    .contributors
                    .iter()
                    .map(|c| (core_people::PersonId(c.person), c.kind))
                    .collect();
            let mut subjects =
                judge::contributor_subjects_for(read, &facts, &judged.power, &contrib_pairs);
            if human_owner_direct {
                subjects.retain(|c| c.person == facts.actor.person);
            }
            subjects
        };
        // The door asks the port, and only when the mode composed (or a contributor's
        // `AskWhenUnsure`) reads its answer; the judgement takes the answer as a value.
        let wants_model = judge::reads_a_model(read, &facts, &judged.power)
            || (!facts.act.reads_only
                && contributors
                    .iter()
                    .any(|c| c.mode == core_checkin::Mode::AskWhenUnsure));
        let model = gate.ports.sure_model.as_deref().filter(|_| wants_model);
        let answer = model.map(|m| m.answer(&sureness_question(&facts.act, &facts.actor)));
        let (wait, _contrib_eval) = judge::does_it_wait_with_contributors(
            read,
            &facts,
            &judged.power,
            answer.as_ref(),
            None,
            &contributors,
        )?;
        // Ruling R1: the Owner's yes to an act further out on this chain covers this act for the same request.
        let covered = matches!(wait, Waits::Ask { .. })
            && f.from_outer
                .cover
                .as_ref()
                .is_some_and(|cover| cover.covers(&facts, &judged, &f.origin));
        f.from_outer.covered.set(covered);
        let wait = if covered {
            Waits::Go(GoBasis::NeverAsk {
                bypassed_by: Vec::new(),
            })
        } else {
            wait
        };
        let beyond = facts
            .act
            .reaches
            .iter()
            .any(|n| !judged.verb.effects.contains(n));
        // Need ADEF-NEW-6: an admission inside a person's act is judged before its ask too, so no ask shows a Grant
        // past the caller's.
        if (beyond
            || judged.verb.name == core_pack_api::ADMIT_AGENT_OF_ACT
            || judged.verb.name == crate::core_body::part_b::checkin::ANSWER)
            && matches!(wait, Waits::Ask { .. })
            && !judged.power.is_setting_proposal()
        {
            body_would_answer(gate, read, f, &judged)?;
        }
        if facts.run_proposal && !matches!(wait, Waits::Ask { .. }) {
            return Err(run_cut::run_narrowed().into());
        }
        // Need G34: outside a scoped cut run, an ordinary forward (or act under one) that would
        // wait for an ask stays refused with `gate.carry_would_hold`. Inside a scoped cut run,
        // `held::hold_act` freezes the immutable `RunBound` reference so it never resumes bare.
        if matches!(wait, Waits::Ask { .. })
            && active_cut.is_none()
            && matches!(
                f.origin,
                Origin::Nested {
                    carried: Some(_),
                    ..
                }
            )
        {
            return Err(Refusal::new(
                core_gate_read::carry::words::CARRY_WOULD_HOLD,
                "a forward that would wait for an ask is refused",
            )
            .into());
        }
        if let Some(active) = &active_cut {
            let preview = Judged {
                wait: wait.clone(),
                ..judged.clone()
            };
            run_cut::admit_cut_wait(active, f, &facts, &preview)?;
        }
        wait
    } else {
        // TRIAL[gate-g6-3]: Check-in's `GoBasis` has no "a settled answer"; a resumed act's judgement carries this value, which nothing reads: the answer is checked and spent by Check-in's `spend`.
        Waits::Go(GoBasis::NeverAsk {
            bypassed_by: Vec::new(),
        })
    };
    Ok(judged)
}

/// Need G34: an answer that keeps no bytes anywhere: no output, row, work, arming, ask to read, model or kit named,
/// and nothing left for a next try. Its receipt word and its next move stand.
fn keeps_nothing(answer: &core_pack_api::Answer) -> bool {
    // A step handed an answer ends its work: a wait it chose (the next try's moment), a give-up word or a receipt word
    // would carry bits of the answer into the run's next step.
    let ends = matches!(answer.next, core_pack_api::NextMove::Done) && answer.ends_in.is_none();
    answer.output.is_empty()
        && answer.batch.is_empty()
        && answer.work.is_empty()
        && answer.arms.is_empty()
        && answer.asked.is_empty()
        && answer.work_about.is_empty()
        && answer.logged_from.is_empty()
        && answer.served_by_model.is_none()
        && answer.handed_kit.is_none()
        && answer.cost.is_none()
        && ends
}

/// The ONE word on "a pack's own work", which Check-in then lets go with no ask when it is reversible work, reaches
/// no guarded effect and does not declare itself one-way (`core_checkin::standing_grant_covers`, the three
/// conditions, written there once): a firing of the pack's own job, and an act reached from inside an act that
/// itself went with no ask as such work — either a filler's entry (need G1) or a plain nested call (`call_verb`)
/// under a pack's own Grant (no person or machine on the chain, no forward). Each is judged on the called verb:
/// its class, its effects, its undo, under the standing Grant(s); a row of the Owner's about asking still holds it.
fn is_a_packs_own_work(f: &Flight, firing: bool) -> bool {
    (matches!(f.actor, ProvedActor::Pack(_)) && firing)
        || (f.from_outer.inside_own_work
            && f.for_whom.is_none_or(|h| h.kind == HolderKind::Pack)
            && matches!(
                &f.origin,
                Origin::Nested {
                    carried: None,
                    chain,
                    ..
                } if !chain.is_empty() && chain.iter().all(|h| h.kind == HolderKind::Pack)
            ))
}

/// True when this act is a direct, non-forwarded act of a proved human Owner (a host call or a
/// pack-chain nested step directly inside one, with no active agent RunCut, no heard rows, and no
/// other person/agent on the chain). Non-actor contributors must not hold a human Owner's own
/// direct act; Owner-level guards, veto windows, and Check-in rows targeting the Owner still apply
/// via `base` (`decide_with_guards`).
fn is_human_owner_direct_act(
    read: &ReadState,
    f: &Flight,
    facts: &judge::WaitFacts,
    active_cut: Option<&run_cut::ActiveCut>,
) -> bool {
    if facts.actor.kind != core_people::PersonKind::Human
        || active_cut.is_some()
        || f.heard.is_some()
        || f.from_outer.heard_rows.is_some()
        || !f.actor.carries_owner_grade()
        || f.for_whom.is_some_and(|h| h != f.actor.holder())
        || !core_grant::is_owner(facts.actor.person, &read.folded.grant, &read.folded.people)
    {
        return false;
    }
    match &f.origin {
        Origin::Host => true,
        Origin::Nested {
            carried: None,
            chain,
            ..
        } => {
            chain.first() == Some(&f.actor.holder())
                && chain.iter().skip(1).all(|h| h.kind == HolderKind::Pack)
        }
        _ => false,
    }
}

/// First effect `act` reaches that its pack declared guarded (`EffectDecl::guarded`), which
/// Check-in's `standing_grant_covers` cannot see because Check-in knows core guarded effects alone
/// (checkin-14). Mirrors `judge::wait_facts_reaching`'s `guarded_by_its_pack`.
fn first_pack_guarded(read: &ReadState, act: &core_checkin::Act) -> Option<Name> {
    act.reaches
        .iter()
        .find(|name| {
            GuardedEffect::of_name(name).is_none()
                && read.tables.effects.get(name).is_some_and(|e| e.guarded)
        })
        .cloned()
}

/// True when `act` reaches an effect declared guarded by its pack (`EffectDecl::guarded`).
fn reaches_pack_guarded(read: &ReadState, act: &core_checkin::Act) -> bool {
    first_pack_guarded(read, act).is_some()
}

/// The ONE check for whether a pack's own work is covered to go unasked under its standing Grant:
/// Check-in's three conditions (`core_checkin::standing_grant_covers`: reversible / standing-grant
/// work class, not one-way, no core guarded effect) AND no pack-declared guarded effect
/// (`reaches_pack_guarded`). Both `judge_flight_or_shortfall` (`decide_wait`) and
/// `outcome_is_told` (the never-hold branch) ask this single function so a guard cannot be added
/// to one branch without the other.
fn pack_standing_grant_covers(
    read: &ReadState,
    act: &core_checkin::Act,
    actor: &core_checkin::Actor,
) -> bool {
    core_checkin::standing_grant_covers(act, actor) && !reaches_pack_guarded(read, act)
}

/// A pack's entry hearing the outcome of its own send (card T12: "an act of the pack's own, under the pack's own
/// Grant, at the act's place; its commit clears the mark ... Pack off, no body here, batch refused: the outcome
/// stands and the mark waits"). The card names every way the mark waits, and an ask is not one of them: the
/// hearing is never handed to Check-in for a wait and so is never held. The power was judged before this, under
/// the pack's own Grant (a missing power refused it). No row of the Owner's about asking holds it: the act that
/// sent was the one asked about, as a send. An entry that reaches a guarded effect is refused here with a word of
/// its own; it is neither held nor run, the mark waits, and Run's tries end the owed work.
fn outcome_is_told(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
) -> Result<Waits, Refusal> {
    let facts = act_facts(gate, read, f, judged)?;
    let guarded = facts
        .act
        .guarded(facts.actor.kind)
        .into_iter()
        .next()
        .map(GuardedEffect::name)
        .or_else(|| first_pack_guarded(read, &facts.act));
    if !matches!(f.origin, Origin::Outcome { .. }) {
        // Need G2: the entry that hears is the pack's own work and is judged by the ONE rule for such work that goes
        // with no ask (`pack_standing_grant_covers`), as a firing of a job is. It cannot be held (its stretch and the
        // cursor's move are one commit), so what a job's act would be held for is refused here: the change stays
        // untold and the job's tries end the owed work.
        if !pack_standing_grant_covers(read, &facts.act, &facts.actor) {
            let what = guarded.map_or_else(
                || "declares itself one-way or is no reversible work".to_string(),
                |g| format!("reaches the guarded effect {g}"),
            );
            // Need G4: the entry of a kind of work is judged by the same one rule, and is not run where it would be held.
            if matches!(f.origin, Origin::Work { .. }) {
                return Err(Refusal::new(
                    words::WORK_ENTRY_GUARDED,
                    format!(
                        "the entry {} of a kind of work {what}; a try is run with no ask, so this entry is not run",
                        judged.verb.name
                    ),
                ));
            }
            // A core port's filler entry that writes is judged by the same one rule (`pack_standing_grant_covers`), never held.
            if matches!(f.origin, Origin::Asked { .. }) {
                return Err(Refusal::new(
                    words::PORT_FILL_GUARDED,
                    format!(
                        "the entry {} that fills a core port {what}; a port's answer is run with no ask, so this entry is not run",
                        judged.verb.name
                    ),
                ));
            }
            let why = format!(
                "the entry {} that hears changes {what}; a change is told with no ask, so it is not told to this entry",
                judged.verb.name
            );
            return Err(Refusal::new(words::HEARING_ENTRY_GUARDED, why));
        }
    } else if let Some(guarded) = guarded {
        let why = format!(
            "the entry {} that hears an outcome reaches the guarded effect {guarded}; an outcome is told with no ask, so it is not told to this entry",
            judged.verb.name,
        );
        return Err(Refusal::new(words::OUTCOME_ENTRY_GUARDED, why));
    }
    Ok(Waits::Go(GoBasis::StandingGrant))
}

/// An act that would wait for a guard only THIS call reaches is asked about only when its body
/// would answer: a caller the body refuses (a mode row loosened, or a pack brought into force, by
/// someone with no right over that row or that give) is refused now, with the body's word, and no
/// ask is opened that no answer could turn into leave. A body writes nothing, so running it on the
/// judgement's view changes nothing; what it answered is dropped. A change of a Setting is not
/// judged here: who may change the key is judged before the wait, in [`act_facts`].
// TRIAL[join-reaches-authority]: the authority over one mode row or one give is judged inside the body, after the wait; the design puts every power before the wait. Built: the body run once more at the door, for these acts alone. It goes when each of the two has a judgement of its own before the wait, as a Setting's key has (`judge::may_change_key`).
fn body_would_answer(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
) -> Result<(), Refusal> {
    let VerbBody::Core(body) = &f.row.body else {
        return Ok(());
    };
    let route =
        hands::route_of(&judged.verb.name, read.folded.rooted).map(|route| route.step.clone());
    let opening_answer_preflight = matches!(route, Some(hands::Step::Answer));
    if route
        .as_ref()
        .is_some_and(|step| !matches!(step, hands::Step::AdmitAgentOfAct | hands::Step::Answer))
    {
        return Ok(());
    }
    // Only a key this machine signs with: an act that a key on the caller's own device must sign cannot be signed
    // at the resume of a wait (no running call hands the act in), so the body refuses it here, before the ask.
    // TRIAL[cw2-g8-sign-before-the-hold]: it goes when the signature is taken before the hold.
    // Setting Pins resume through q58 (SIGN_THIS_FIRST on the caller's device), so a proved person
    // holding their own device key must enter Check-in rather than refusing NO_KEY_HERE before the ask.
    let is_setting_pin = matches!(
        crate::core_body::part_a::setting::changed_by(&judged.verb.name, &judged.input.args),
        Some(crate::core_body::part_a::setting::Changed::Pin(_))
    );
    let signer = if is_setting_pin {
        sign::acting_key(gate, read, &judged.actor)
    } else {
        sign::signer_for(gate, &read.folded, &judged.actor).map(|(_, public)| public)
    };
    let active_cut = run_cut::cut_for(read, f)?;
    let parent_fields = crate::tables::parent_fields(gate, &read.tables);
    let core = CoreFacts {
        folded: &read.folded,
        tables: &read.tables,
        machine: read.machine,
        copy: read.copy,
        times: read.times,
        signer,
        large_bytes_of: &|key| read.snapshot.blobs_of_row(key),
        children_in_vault: &|key, field| core_memory::children_of(&read.snapshot, key, field),
        live_held_of: &|row| core_pack::catalogue::live_held(&read.snapshot, row),
        called_by: f.from_outer.by_pack.as_ref(),
        parent_fields: &parent_fields,
        grant_basis: judged.power.grant_basis.clone(),
        heard_rows: None,
        person_labels_of: &|person| crate::types::person_labels_of(&read.snapshot, person),
    };
    let view = run_cut::apply_sight(judged.view(read), active_cut.as_ref());
    if opening_answer_preflight {
        crate::meter::check_quote_reply(read, f, judged, &judged.context(), &f.input)?;
        if let Ok((args, grant_target)) =
            crate::core_body::part_b::checkin::decode_answer_args(&f.input)
            && let Ok((ask, _)) = core_checkin::read_ask(&read.snapshot, args.ask)
        {
            if ask.is_power_ask() {
                return opening::answer::preflight(
                    gate,
                    read,
                    judged,
                    f,
                    &judged.context(),
                    &core,
                    &args,
                    grant_target.as_ref(),
                    &ask,
                );
            }
            return setting_proposal::preflight_answer(
                gate,
                read,
                judged,
                f,
                &judged.context(),
                &view,
                &core,
                &args,
                grant_target.as_ref(),
                &ask,
            );
        }
        return Ok(());
    }
    if route.is_some() {
        use core_gate_bodies::core_body::part_b::pack_tap::act_admission;
        return act_admission(&judged.context(), &view, &f.input, &core).map(|_| ());
    }
    if let Some(face) = face_body(&judged.verb.name) {
        let file_packs = file_packs_shown(read, judged, active_cut.as_ref());
        let may_read = |verb: &Name, place| {
            may_read_file_for(read, judged, f, active_cut.as_ref(), verb, place)
        };
        return face(
            &judged.context(),
            &view,
            &read.snapshot,
            Some(&file_packs),
            &may_read,
            &f.input,
            &core,
        )
        .map(|_| ());
    }
    body(&judged.context(), &view, &f.input, &core).map(|_| ())
}

/// Both preflight and execution must judge a face against the caller's narrowed file view.
fn face_body(verb: &Name) -> Option<people::FaceBody> {
    if *verb == people::SET_OWN_FACE {
        Some(people::set_own_face_with_files)
    } else if *verb == people::READ {
        Some(people::read_who_is_in_with_files)
    } else if *verb == project::SET_FACE {
        Some(project::set_face_with_files)
    } else if *verb == project::READ_CHILDREN {
        Some(project::read_children_with_files)
    } else if *verb == project::READ {
        Some(project::read_project_with_files)
    } else {
        None
    }
}

/// Check-in's facts of one act, with ALL it reaches and what covers it: the effects its verb
/// declares for every call and, through the one door `core_body::reaches`, the guarded effects THIS
/// call reaches beyond them (card T15: a guard bound to the change, not to the verb), read on the
/// view the judgement reads; the Owner's own two exempt acts and the undo window of the person the
/// act is for are read from that whole set (`judge::wait_facts_reaching`). A change of a Setting is
/// judged here for who may make it (`judge::may_change_key`): a risky key changed by someone who
/// is no Owner and holds no Grant of the Owner's that names it is refused before any wait, and under
/// such a Grant the key's guard is granted (card T10), so the act asks nobody for it. The first
/// judgement, a judgement after a hook's rewrite, the held act's row and a resume all take their
/// answer here, so they are judged on the same one, and a Grant taken back while the act was held
/// refuses it at the resume.
pub(super) fn act_facts(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
) -> Result<judge::WaitFacts, Refusal> {
    let mut more = BTreeSet::new();
    if let VerbBody::Core(_) = &f.row.body {
        let signer = sign::signer_for(gate, &read.folded, &judged.actor).map(|(_, public)| public);
        let parent_fields = crate::tables::parent_fields(gate, &read.tables);
        let core = CoreFacts {
            folded: &read.folded,
            tables: &read.tables,
            machine: read.machine,
            copy: read.copy,
            times: read.times,
            signer,
            large_bytes_of: &|key| read.snapshot.blobs_of_row(key),
            children_in_vault: &|key, field| core_memory::children_of(&read.snapshot, key, field),
            live_held_of: &|row| core_pack::catalogue::live_held(&read.snapshot, row),
            called_by: f.from_outer.by_pack.as_ref(),
            parent_fields: &parent_fields,
            grant_basis: judged.power.grant_basis.clone(),
            heard_rows: None,
            person_labels_of: &|person| crate::types::person_labels_of(&read.snapshot, person),
        };
        let active_cut = run_cut::cut_for(read, f)?;
        let view = run_cut::apply_sight(judged.view(read), active_cut.as_ref());
        let reached = core_gate_bodies::core_body::reaches(
            &judged.verb.name,
            &judged.context(),
            &view,
            &f.input,
            &core,
        )?;
        let declared = judged.verb.effects.iter().cloned().collect();
        more.extend(
            core_checkin::undeclared_guarded(&declared, &reached)
                .into_iter()
                .map(GuardedEffect::name),
        );
    }
    let mut facts = judge::wait_facts_reaching(
        read,
        f.call,
        &judged.verb,
        &f.input,
        &f.actor,
        &judged.power,
        &more,
        f.for_whom,
    );
    // Card T23: an owning act outside Grant is known by what its verb declares it reaches, the vault's end or its
    // root, and asks a proof at owner grade before any wait.
    use crate::core_body::part_b::effects::{END, ROOT};
    if matches!(f.row.body, VerbBody::Core(_))
        && judged
            .verb
            .effects
            .iter()
            .any(|effect| [END, ROOT].contains(effect))
    {
        judge::owner_grade_proved(&f.actor)?;
    }
    // The ONE place a change of a Setting is judged before the wait, for every verb of the bodies' one list
    // (`setting::changed_by`): who may change the key, and card T23's "more than a sign-in" for a risky key or a mark.
    use crate::core_body::part_a::setting::{Changed, changed_by};
    match changed_by(&judged.verb.name, &judged.input.args)
        .filter(|_| matches!(f.row.body, VerbBody::Core(_)))
    {
        Some(Changed::Value(key)) => {
            if judged.power.is_setting_proposal() {
                facts.act.effect = setting_proposal::bound_effect(gate, read, f, judged)?;
                facts.act.owner_own = None;
            } else if let core_setting::MayChange::UnderOwnerGrant(_) =
                judge::may_change_key(read, &f.actor, &judged.power, &key)?
            {
                // The Grant covers the guard on a loosening (T10). A tightening or a repeat
                // reaches no guard, but changing a risky key is not an agent's ordinary work.
                // Let a row or role, not the reversible-work fallback, waive Check-in.
                if facts.actor.kind == core_people::PersonKind::Agent
                    && matches!(f.actor, ProvedActor::Person(_))
                {
                    facts.persons_default = false;
                }
                facts.granted.insert(GuardedEffect::SecurityControlOff);
            }
        }
        Some(Changed::Pin(key)) => {
            // Explicit Pin override on a Risky key: an unsuppressed exact-key Owner Grant holder at
            // Reach::Vault must STILL obtain Check-in approval — never silently grant
            // GuardedEffect::SecurityControlOff.
            let (_, slot_place) = judge::setting_pin_target(&judged.verb.name, &judged.input.args)
                .ok_or_else(|| {
                    Refusal::new(
                        crate::words::INPUT_UNREADABLE,
                        "invalid Setting Pin arguments",
                    )
                })?;
            let _ = judge::may_change_pin_key(read, &f.actor, &judged.power, &key, &slot_place)?;
        }
        Some(Changed::Install(keys)) => {
            // One effect may cover several keys. Never let a Grant on the first stand
            // in for another key (including after a hold or a change of authority).
            let mut granted = !keys.is_empty();
            for key in keys {
                granted &= matches!(
                    judge::may_change_key(read, &f.actor, &judged.power, &key)?,
                    core_setting::MayChange::UnderOwnerGrant(_)
                );
            }
            if granted {
                facts.granted.insert(GuardedEffect::SecurityControlOff);
            }
        }
        Some(Changed::Mark(_)) => judge::more_than_a_sign_in_for_a_mark(read, &f.actor)?,
        None => {
            if !matches!(f.row.body, VerbBody::Core(_))
                && let Some(key) = judged
                    .verb
                    .power
                    .as_str()
                    .strip_prefix("setting.key.")
                    .and_then(|k| Name::parse(k).ok())
            {
                judge::may_change_key(read, &f.actor, &judged.power, &key)?;
            }
        }
    }
    // Card T10: "Two of the Owner's own acts take no confirm: switching off the Owner's own guard, and the Owner's own
    // export." A proved Owner's export is handed to Check-in as his own, so it goes before the mode in force is read: no
    // policy row, his own included, holds it back; Check-in checks the Owner and the guarded effects again.
    // TRIAL[seam-checkin-export]: the export is known here by its two verbs' names; it is read from what the verb reaches (`judge::wait_facts_reaching`) once the seam holds an effect name for a verb to declare.
    use crate::core_body::part_b::replica::{EXPORT, EXPORT_WITH_SECRETS};
    if facts.actor.is_owner
        && facts.act.own_data.is_none()
        && [EXPORT, EXPORT_WITH_SECRETS].contains(&judged.verb.name)
    {
        facts.act.owner_own = Some(core_checkin::OwnerOwnAct::OwnExport);
    }
    // Need G34: a forward, and an act under one, is composed WITHOUT the owner role: the Owner's forward of a cell that
    // is never-ask only by that role asks as a member's would (and, asking, is refused `gate.carry_would_hold`).
    if matches!(
        f.origin,
        Origin::Nested {
            carried: Some(_),
            ..
        }
    ) && facts.actor.role.as_ref() == Some(&core_decls::grant::roles::OWNER)
    {
        facts.actor.role = Some(core_decls::grant::roles::MEMBER);
    }
    Ok(facts)
}

/// The pause of an unused app's or agent's Grant (S19): the last use of each such Grant the act stood under, in the
/// act's commit, a read's included; a Grant used again within a day keeps its row, so a reading agent does not write
/// at each read. A person's Grant has no row.
fn last_uses(read: &ReadState, under: &[Id], times: Times) -> Batch {
    let (grants, people) = (&read.folded.grant, &read.folded.people);
    let day = core_decls::schedule::DAY_MS;
    let unique: BTreeSet<core_grant::GrantId> =
        under.iter().copied().map(core_grant::GrantId).collect();
    unique
        .into_iter()
        .filter(|g| {
            grants.grant(g).is_some_and(|(grant, _)| {
                core_grant::access::is_app_or_agent(&grant.holder, people)
            })
        })
        .filter(|g| {
            core_grant::access::last_use_of(&read.snapshot, g)
                .is_none_or(|at| times.recording.0.saturating_sub(at.0) >= day)
        })
        .fold(Batch::new(), |batch, g| {
            batch.put(core_grant::access::last_use_row(
                g,
                times.recording,
                &core_vault::log::log_place(),
            ))
        })
}

/// The last use of each Grant of an app or agent a signed give of this act makes, at the give's moment (S19): an
/// unused Grant pauses counted from its give.
fn last_uses_at_give(read: &ReadState, signed: &[core_vault::SignedAct], times: Times) -> Batch {
    signed
        .iter()
        .filter(|act| act.body.kind == core_grant::act_kinds::GIVE)
        .filter(|act| {
            act.read::<core_grant::fold::Give>().is_some_and(|g| {
                core_grant::access::is_app_or_agent(&g.holder, &read.folded.people)
            })
        })
        .fold(Batch::new(), |batch, act| {
            batch.put(core_grant::access::last_use_row(
                core_grant::GrantId::of(&[&act.id().0.to_stored()]),
                times.recording,
                &core_vault::log::log_place(),
            ))
        })
}

/// Card T23-FIRST-KEY: the sudo mode that let a RISKY change of a Setting (a risky key's value, or a mark) through the
/// door, when the sign-in alone would not have (`judge::sudo_in_place_of_a_key`); none for any other act.
fn sudo_used(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
) -> Result<Option<(core_people::PersonId, core_checkin::SudoRow, u64)>, Refusal> {
    use crate::core_body::part_a::setting::{Changed, changed_by};
    let risky = match changed_by(&judged.verb.name, &judged.input.args)
        .filter(|_| matches!(f.row.body, VerbBody::Core(_)))
    {
        Some(Changed::Value(key) | Changed::Pin(key)) => {
            judge::mark_of_key(read, &key)? == core_decls::setting::SetBy::Risky
        }
        Some(Changed::Install(keys)) => {
            let mut risky = false;
            for key in keys {
                risky |= judge::mark_of_key(read, &key)? == core_decls::setting::SetBy::Risky;
            }
            risky
        }
        Some(Changed::Mark(_)) => true,
        None => false,
    };
    Ok(risky
        .then(|| judge::sudo_in_place_of_a_key(read, &f.actor))
        .flatten())
}

/// What stopped an act before its hold: the refusal, the judgement when it was reached, and the stage it is recorded at.
type Stopped = (Refusal, Option<Box<Judged>>, Stage);

/// The door's one order from the judgement to the hold's step: the judgement, then for a first run the hooks and the
/// wait, and for a resumed act the check that it is still the effect that was asked about. [`go_on`] and
/// [`hold_before`] both take these steps here, so the tick's hold of a paid firing is taken only for an act the door
/// itself would hold for. An act that waits for an ask comes back judged, with `Waits::Ask`: the caller holds it or
/// refuses it, and takes no hold of money for it.
enum HoldStop {
    Stopped(Stopped),
    Shortfall(required_power::PowerShortfall),
}

fn to_the_hold(
    gate: &mut Gate,
    read: &ReadState,
    f: &mut Flight,
) -> Result<(Judged, Vec<HookNote>, Vec<held::HookAskContext>), HoldStop> {
    let mut judged = match judge_flight_or_shortfall(gate, read, f, !f.went_on_before()) {
        Ok(j) => j,
        Err(required_power::JudgePowerOutcome::Shortfall(sf)) => {
            return Err(HoldStop::Shortfall(sf));
        }
        Err(required_power::JudgePowerOutcome::Refused(r)) => {
            let stage = if f.went_on_before() {
                Stage::Write
            } else {
                Stage::Judging
            };
            return Err(HoldStop::Stopped((r, None, stage)));
        }
        Err(required_power::JudgePowerOutcome::Power(_)) => unreachable!(),
    };
    let mut notes = Vec::new();
    let mut hook_asks = Vec::new();
    if !f.went_on_before() {
        if f.from_outer.launch_cut.is_some() && f.from_outer.original_launch_place.is_none() {
            f.from_outer.original_launch_place = Some(judged.input.place);
        }
        let active_cut = match run_cut::cut_for(read, f) {
            Ok(active) => active,
            Err(r) => {
                return Err(HoldStop::Stopped((
                    r,
                    Some(Box::new(judged)),
                    Stage::Judging,
                )));
            }
        };
        // The hooks ran before the act was held; a resumed act runs the frozen (rewritten) input.
        // A hook with the install power is still not the person who approved the card.
        let install = (judged.verb.name == core_pack::verbs::INSTALL).then(|| f.input.clone());
        let hooked =
            hooks::before_with_ask(gate, read, f, &mut judged, active_cut.as_ref(), &mut notes);
        if install.is_some_and(|original| original != f.input) {
            return Err(HoldStop::Stopped((
                Refusal::new(
                    crate::words::STALE,
                    "an install may not be rewritten after approval",
                ),
                Some(Box::new(judged)),
                Stage::Judging,
            )));
        }
        f.notes = notes.clone();
        match hooked {
            Ok(asks) => hook_asks = asks,
            Err(r) => {
                return Err(HoldStop::Stopped((
                    r,
                    Some(Box::new(judged)),
                    Stage::Judging,
                )));
            }
        }
        if matches!(judged.wait, Waits::Ask { .. })
            && let VerbBody::Core(_) = &f.row.body
            && hands::route_of(&judged.verb.name, read.folded.rooted).is_some_and(|route| {
                hands::carries_value_after_door(
                    route,
                    &f.input,
                    f.from_outer.deposited.0,
                    &gate.keystore,
                )
            })
        {
            let r = Refusal::new(
                words::VALUE_NEVER_HELD,
                format!(
                    "{} carries a secret's value in its input and would wait for an ask; it is never held",
                    judged.verb.name
                ),
            );
            return Err(HoldStop::Stopped((
                r,
                Some(Box::new(judged)),
                Stage::Judging,
            )));
        }
        if matches!(judged.wait, Waits::Ask { .. })
            && let Err(r) = session_evidence::forbid_hold_with_secret(gate, &judged)
        {
            return Err(HoldStop::Stopped((
                r,
                Some(Box::new(judged)),
                Stage::Judging,
            )));
        }
        // TRUST-N7: a frame its own pack cannot read as the verb's input form is refused here,
        // ahead of holding (on both normal `go_on` and paid `hold_before`).
        if matches!(judged.wait, Waits::Ask { .. })
            && let VerbBody::Pack(body) = &f.row.body
            && !body.reads_input(&judged.verb.name, &f.input)
        {
            let unreadable = Refusal::new(
                crate::words::INPUT_UNREADABLE,
                format!(
                    "the pack of {} cannot read this frame as the verb's input form; nothing of it is held",
                    judged.verb.name
                ),
            );
            return Err(HoldStop::Stopped((
                unreadable,
                Some(Box::new(judged)),
                Stage::Judging,
            )));
        }
    } else if let Some((held, _)) = &f.resumed {
        // GA-4: only for the exact effect that was asked about.
        let base_effect =
            judge::effect_of(f.call, &judged.verb.name, &f.input, &judged.input.place);
        let effect = held::expected_resumed_effect(&read.snapshot, held, base_effect);
        if effect != Some(held.effect) {
            let r = Refusal::new(
                core_checkin::words::OTHER_EFFECT,
                "the held act's frozen input is not the effect that was asked about",
            );
            return Err(HoldStop::Stopped((r, Some(Box::new(judged)), Stage::Write)));
        }
        // The same door as at the hold: what the act reaches on today's rows is what was asked about.
        let more = act_facts(gate, read, f, &judged).map(|facts| {
            facts
                .act
                .reaches
                .into_iter()
                .find(|n| !held.reaches.contains(n))
        });
        match more {
            Ok(None) => {}
            Ok(Some(effect)) => {
                let r = Refusal::new(
                    core_checkin::words::OTHER_EFFECT,
                    format!(
                        "the held act now reaches {effect}, which the ask it waited for did not name"
                    ),
                );
                return Err(HoldStop::Stopped((r, Some(Box::new(judged)), Stage::Write)));
            }
            Err(r) => return Err(HoldStop::Stopped((r, Some(Box::new(judged)), Stage::Write))),
        }
    }
    Ok((judged, notes, hook_asks))
}

/// From the judgement to the end ([`to_the_end`]), and then what an act that ended REFUSED owes the inner acts its
/// body left held (the packs' need SUM-HELD-ORPHAN): nothing of such an act landed, so nobody waits for them and
/// they end with it. An act that is itself held, or kept waiting, has not ended.
/// CHOICE[held-inner-of-a-done-act]: an act that ends DONE and was told that an inner act of its own is held chose
/// to go on without it: its own rows landed, and the held inner act stands for the person who is asked (a pack's
/// job that asks for a one-way delete and goes on is the case that is built on it). It is not dropped.
fn go_on(gate: &mut Gate, f: Flight, times: Times, asked: &mut Vec<AskedToRead>) -> CallAnswer {
    go_on_boxed(gate, Box::new(f), times, asked)
}

#[inline(never)]
fn go_on_boxed(
    gate: &mut Gate,
    f: Box<Flight>,
    times: Times,
    asked: &mut Vec<AskedToRead>,
) -> CallAnswer {
    let (call, waited) = (f.call, f.waited.is_some());
    // CHOICE[held-inner-of-a-told-entry]: an entry that hears and a try of a pack's work cannot wait (they end in
    // one commit) and are refused when an inner act of theirs is held; the core tells the same stretch, or tries
    // the same work, again under the same call, and that next run finds the inner act. So their held inner acts
    // stand: the act that waits for them is the next telling, and the Owner's yes is not spent for nothing.
    let told_again_by_the_core = f.heard.is_some() || matches!(f.origin, Origin::Work { .. });
    // Need G3: the act gives back its hold on each part its body staged at its end, done, held or refused; a part a
    // row uses stays, and so does one another open act still holds (`Gate::staged_parts`, the Store's holds).
    let staged_before = gate.staged_parts.len();
    let previous = gate.metered;
    gate.metered = match crate::meter::continuation(gate, &f) {
        Ok(binding) => binding,
        // A yes that comes after the issuer gave the money back buys nothing, and the held act ends with it.
        Err(r) if f.resumed.is_some() && crate::meter::given_back(gate, f.call) => {
            return refuse(gate, &f, None, r, Stage::Body, times);
        }
        Err(r) => return unstored(r),
    };
    let direct = session::direct_run(gate, &f);
    let answer = to_the_end(gate, f, times, asked);
    gate.metered = previous;
    session::retire_direct(gate, direct, call, &answer);
    for part in gate.staged_parts.split_off(staged_before) {
        commit::unstage_blob(gate, &part);
    }
    let carry_leak_refused = matches!(
        &answer,
        CallAnswer::Refused { refusal, .. }
            if refusal.word == core_gate_read::carry::words::CARRY_ANSWER_NOT_KEPT
    );
    let told = gate.told_held.remove(&call) && (!told_again_by_the_core || carry_leak_refused);
    let ended_refused = match &answer {
        CallAnswer::Held { .. } | CallAnswer::Done { .. } => false,
        // A resumed act that is still held after a refusal ("sign this first", `refuse`) has not ended.
        CallAnswer::Refused { .. } => {
            read_held(&gate.store.snapshot(), &judge::held_of(call)).is_none()
        }
    };
    if ended_refused && (told || waited) {
        end_inner_acts_of(gate, call, times);
    }
    answer
}

/// Every held or waiting act that the body of the act `outer` started ends, now that `outer` ended refused or
/// dropped without waiting on it: a held act is dropped with its receipt and its ask withdrawn ([`drop_held_clearing`]); an act that waits
/// is dropped from its row, and its own inner acts end with it in turn ([`drop_waiting`]). So the Owner's later yes
/// runs nothing for an act nobody waits for. A drop that refuses leaves that one act as it was.
pub(crate) fn end_inner_acts_of(gate: &mut Gate, outer: CallId, times: Times) {
    let word = crate::words::OUTER_ACT_ENDED;
    let view = gate.store.snapshot();
    let held: Vec<HeldId> = view
        .scan(&crate::kinds::TABLE_HELD, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read::<HeldAct>())
        .filter(|act| act.origin.outer() == Some(outer))
        .map(|act| act.id)
        .collect();
    let waiting: Vec<(WaitingAct, Id)> = view
        .scan(&crate::kinds::TABLE_WAITING, &[])
        .into_iter()
        .filter_map(|(_, row)| Some((row.read::<WaitingAct>()?, row.version())))
        .filter(|(act, _)| act.origin.outer() == Some(outer))
        .collect();
    drop(view);
    for id in held {
        let _ = drop_held_clearing(gate, id, word.clone(), Vec::new(), times);
    }
    for (act, version) in waiting {
        let why = Refusal::new(
            word.clone(),
            format!(
                "the act that called {} ended without waiting on it; an inner act ends with its outer act",
                act.verb
            ),
        );
        drop_waiting(gate, act.inner, act, version, Vec::new(), Some(why), times);
    }
}

#[inline(never)]
fn read_state_boxed(gate: &Gate, times: Times) -> Box<ReadState> {
    Box::new(gate.read_state(times))
}

#[inline(never)]
fn run_request_opening(
    gate: &mut Gate,
    read: &ReadState,
    f: Box<Flight>,
    times: Times,
) -> CallAnswer {
    opening::request_opening(gate, read, *f, times)
}

#[inline(never)]
fn to_the_hold_boxed(
    gate: &mut Gate,
    read: &ReadState,
    f: &mut Flight,
) -> Result<(Box<Judged>, Vec<HookNote>), HoldStop> {
    to_the_hold(gate, read, f).map(|(judged, notes, _)| (Box::new(judged), notes))
}

#[inline(never)]
fn to_the_hold_boxed_with_asks(
    gate: &mut Gate,
    read: &ReadState,
    f: &mut Flight,
) -> Result<(Box<Judged>, Vec<HookNote>, Vec<held::HookAskContext>), HoldStop> {
    to_the_hold(gate, read, f).map(|(judged, notes, asks)| (Box::new(judged), notes, asks))
}

fn inner_read_has_rows_or_sources(read: &InnerRead) -> bool {
    !read.served.is_empty()
        || match &read.sources {
            core_scope::reader::Sources::Unproved => true,
            core_scope::reader::Sources::Proved(sources) => !sources.is_empty(),
        }
}

fn record_view_read_inside(gate: &mut Gate, f: &Flight, read: InnerRead) {
    if nested::view_read::in_view_read()
        && matches!(f.origin, Origin::Nested { .. })
        && inner_read_has_rows_or_sources(&read)
    {
        gate.read_inside = Some(read);
    }
}

fn record_view_read_inside_from_view(
    gate: &mut Gate,
    f: &Flight,
    view: &crate::view::NarrowedView,
    inside: &[InnerRead],
    read_bytes: bool,
) {
    if !nested::view_read::in_view_read() || !matches!(f.origin, Origin::Nested { .. }) {
        return;
    }
    let served: Vec<RowKey> = view
        .served()
        .into_iter()
        .map(|s| s.key)
        .chain(inside.iter().flat_map(|inner| inner.served.iter().cloned()))
        .collect();
    let sources = InnerRead::joined(view.sources(), inside);
    record_view_read_inside(
        gate,
        f,
        InnerRead {
            served,
            sources,
            read_bytes,
            floor: None,
            held_from_helper: false,
        },
    );
}

fn clamp_outer_audience_refusal(
    profile: impl FnOnce() -> core_scope::disclosure::DisclosureProfile,
    judged: &Judged,
    view: &crate::view::NarrowedView,
    inside: &[InnerRead],
    times: Times,
    err: Refusal,
) -> Refusal {
    if nested::view_read::in_view_read()
        || judged.verb.shows_to == core_pack_api::ShownTo::Caller
        || judged.audience.route.is_some()
    {
        return err;
    }
    let sources = InnerRead::joined(view.sources(), inside);
    let has_sources = match &sources {
        core_scope::reader::Sources::Unproved => true,
        core_scope::reader::Sources::Proved(s) => !s.is_empty(),
    };
    if !has_sources {
        return err;
    }
    match judged
        .audience
        .bind_sources_with_profile(&sources, times.authority, profile())
    {
        Ok(_) => err,
        Err(audience_refusal) => audience_refusal,
    }
}

#[inline(never)]
fn finish_to_the_end(
    gate: &mut Gate,
    f: &Flight,
    judged: &Judged,
    mut out: BodyOut,
    notes: Vec<HookNote>,
    times: Times,
    asked: &mut Vec<AskedToRead>,
) -> CallAnswer {
    if let Some(cover) = f
        .from_outer
        .cover
        .as_ref()
        .filter(|_| f.from_outer.covered.get() && !out.outside.is_empty())
    {
        cover.sent(judged.call);
    }
    let read_inside = matches!(f.origin, Origin::Nested { .. }).then(|| InnerRead {
        served: out
            .served
            .iter()
            .map(|s| s.key.clone())
            .chain(out.read_inside.iter().cloned())
            .collect(),
        sources: out.sources.clone(),
        read_bytes: out.read_bytes,
        floor: out.floor.clone(),
        held_from_helper: out.held_from_helper,
    });
    if matches!(f.origin, Origin::Work { .. }) && !out.outside.is_empty() {
        if let Some(read) = read_inside {
            record_view_read_inside(gate, f, read);
        }
        let r = Refusal::new(
            words::WORK_ENTRY_GUARDED,
            format!(
                "the entry {} of a kind of work called an operation that leaves the vault as an effect; a try is run with no ask, and a send asks",
                judged.verb.name
            ),
        );
        return refuse(gate, f, Some(judged), r, Stage::Body, times);
    }
    if f.heard.is_some() && !out.outside.is_empty() {
        if let Some(read) = read_inside {
            record_view_read_inside(gate, f, read);
        }
        let r = Refusal::new(
            words::HEARING_ENTRY_GUARDED,
            format!(
                "the entry {} that hears called an operation that leaves the vault as an effect; a change is told with no ask, and a send asks",
                judged.verb.name
            ),
        );
        return refuse(gate, f, Some(judged), r, Stage::Body, times);
    }
    if matches!(f.origin, Origin::Asked { .. }) && !out.outside.is_empty() {
        if let Some(read) = read_inside {
            record_view_read_inside(gate, f, read);
        }
        let r = Refusal::new(
            words::PORT_FILL_GUARDED,
            format!(
                "the entry {} that fills a core port called an operation that leaves the vault as an effect; a port's answer is run with no ask, and a send asks",
                judged.verb.name
            ),
        );
        return refuse(gate, f, Some(judged), r, Stage::Body, times);
    }
    let told = std::mem::take(&mut out.asked);
    let answer = feed_and_write(gate, f, judged, out, notes, times);
    if matches!(answer, CallAnswer::Done { .. }) {
        *asked = told;
        gate.read_inside = read_inside;
    } else if matches!(answer, CallAnswer::Refused { .. })
        && let Some(read) = read_inside
    {
        record_view_read_inside(gate, f, read);
    }
    answer
}

/// [`write`] for an act whose body ran to its end, on its own or at the recall door ([`recall`]), with its uses
/// (objective 52): what the body was handed whole is a use of it, so every row it was served but those a search, a walk
/// or a sum only weighed. They are fed before the commit, so that the commit's erase or delete of a thing takes that
/// use with it. What the act writes holds its use in its own stamp.
fn feed_and_write(
    gate: &mut Gate,
    f: &Flight,
    judged: &Judged,
    out: BodyOut,
    notes: Vec<HookNote>,
    times: Times,
) -> CallAnswer {
    let handed = out
        .served
        .iter()
        .map(|s| &s.key)
        .filter(|key| !out.weighed.contains(*key));
    crate::tier_of::fed(gate, handed, times.recording);
    let answer = write(gate, f, judged, out, notes, times);
    // A batch of uses that filled is written once the outermost act is done with the Store.
    if gate.nested == 0 {
        crate::tier_of::write_due(gate, times);
    }
    answer
}

/// From the judgement to the end: hooks, the wait, the hold, the body, the write.
fn to_the_end(
    gate: &mut Gate,
    mut f: Box<Flight>,
    times: Times,
    asked: &mut Vec<AskedToRead>,
) -> CallAnswer {
    let read = read_state_boxed(gate, times);
    if !f.went_on_before()
        && f.row.owner == core_pack::CORE
        && f.row.entry.decl.name == core_gate_read::opening::REQUEST_OPENING
    {
        return run_request_opening(gate, &read, f, times);
    }
    let (mut judged, notes, hook_asks) = match to_the_hold_boxed_with_asks(gate, &read, &mut f) {
        Ok(reached) => reached,
        Err(HoldStop::Shortfall(shortfall)) => {
            return required_power::handle_shortfall(gate, &read, &f, shortfall, times);
        }
        Err(HoldStop::Stopped((r, None, Stage::Judging)))
            if r.word == core_grant::words::MISSING_POWER =>
        {
            return held::request_change(gate, &read, &f, times)
                .unwrap_or_else(|| refuse(gate, &f, None, r, Stage::Judging, times));
        }
        Err(HoldStop::Stopped((r, judged, stage))) => {
            return refuse(gate, &f, judged.as_deref(), r, stage, times);
        }
    };
    let key = crate::effect::IntentKey {
        call: f.call,
        number: 0,
    };
    if (f.resumed.is_some() || f.waited.as_ref().is_some_and(|w| w.inner == key.awaited()))
        && let Some(word) = gate.named_denial(key)
    {
        if let Err(r) = session_evidence::forbid_hold_with_secret(gate, &judged) {
            return refuse(gate, &f, Some(&judged), r, Stage::Judging, times);
        }
        return held::policy_hold(gate, &f, &judged, word, times);
    }
    let active_quote = gate
        .quoted_call
        .as_ref()
        .filter(|a| a.call == f.call)
        .cloned();
    if let Some(active) = active_quote {
        if let Err(r) = readable_draw(&f, &judged) {
            return refuse(gate, &f, Some(&judged), r, Stage::Judging, times);
        }
        let (line, price_pin, price_at) = match crate::meter::validate_quoted_flight(
            gate,
            &read,
            &f,
            &judged,
            &active.quoted,
            active.by_standing,
            times,
        ) {
            Ok(v) => v,
            Err(r) => return refuse(gate, &f, Some(&judged), r, Stage::Judging, times),
        };
        let room = match crate::meter::check_quote_room(
            gate,
            &read.snapshot,
            &active.quoted,
            &line,
            f.call,
            times,
            price_at,
        ) {
            Ok(room) => room,
            Err(r) => return refuse(gate, &f, Some(&judged), r, Stage::Judging, times),
        };
        if room.short() {
            match crate::meter::block_quoted_shortfall(
                gate,
                &read,
                &f,
                &judged,
                &active.quoted,
                line,
                price_pin,
                price_at,
                times,
            ) {
                Ok((batch, refusal)) => {
                    return refuse_with(
                        gate,
                        &f,
                        Some(&judged),
                        refusal,
                        Stage::Judging,
                        times,
                        batch,
                    );
                }
                Err(r) => return refuse(gate, &f, Some(&judged), r, Stage::Judging, times),
            }
        }
        if !f.went_on_before()
            && (!hook_asks.is_empty()
                || !crate::meter::is_standing_go(&judged.wait, &f.origin, &f.actor, &read)
                || judged.power.is_proposal_grant())
        {
            if let Err(r) = session_evidence::forbid_hold_with_secret(gate, &judged) {
                return refuse(gate, &f, Some(&judged), r, Stage::Judging, times);
            }
            return held::hold_quote_act(
                gate,
                &read,
                &f,
                &judged,
                &active.quoted,
                &line,
                &room,
                price_pin,
                &hook_asks,
                times,
            );
        }
    } else {
        if !f.went_on_before()
            && let Waits::Ask { plan, ladder } = &judged.wait
        {
            if let Err(r) = session_evidence::forbid_hold_with_secret(gate, &judged) {
                return refuse(gate, &f, Some(&judged), r, Stage::Judging, times);
            }
            if let Some(cut) = &f.from_outer.launch_cut {
                match run_cut::pending_launch_draft(&read, &f, &judged, cut) {
                    Ok(draft) => gate.pending_hold_cut = Some((f.call, draft)),
                    Err(r) => return refuse(gate, &f, Some(&judged), r, Stage::Judging, times),
                }
            }
            let held_answer = held::hold_act_with_hook_asks(
                gate,
                &read,
                &f,
                &judged,
                plan,
                ladder.clone(),
                &hook_asks,
                times,
            );
            gate.pending_hold_cut = None;
            return held_answer;
        }
        match hold_money(gate, &read, &mut f, &mut judged, times) {
            Ok(Funding::Ready(_)) => {}
            Ok(Funding::Stopped(answer)) => return answer,
            Err(r) => return refuse(gate, &f, Some(&judged), r, Stage::Judging, times),
        }
    }
    if !f.went_on_before()
        && let Err(r) = GATE_LIFE.go(ActState::Called, ActMove::ProveAndJudge, ActState::Go)
    {
        return refuse(gate, &f, Some(&judged), r, Stage::Judging, times);
    }
    // Ruling R1: an act the yes further out went for is spent under it here, where it goes on.
    if let Some(cover) = f
        .from_outer
        .cover
        .as_ref()
        .filter(|_| f.from_outer.covered.get())
    {
        cover.spend(&judged, &f.origin);
    }
    let out = match session_evidence::run_body_guarded(gate, &read, &f, &judged, times) {
        Ok(Ran::Answered(out)) => out,
        // Need G2: an entry that hears does its stretch in ONE commit, with the cursor; it cannot wait on a held act.
        Ok(Ran::WaitsOn(..)) if f.heard.is_some() => {
            let r = Refusal::new(
                words::HEARING_ENTRY_GUARDED,
                format!(
                    "the entry {} that hears would wait on an inner act that is held; its stretch is done in one commit or not at all",
                    judged.verb.name
                ),
            );
            return refuse(gate, &f, Some(&judged), r, Stage::Body, times);
        }
        // TRIAL[cw2-g4-wait]: the next move "wait on a held act" is not built for a try of a pack's work: the act that waits is kept and resumed with a host's origin (`FrozenOrigin`), which reaches no entry only the core calls, and its try would have to be parked on the held row as a held firing's is (`tick::due::end_held_firing`). Built: the try fails with a word that says so, and Run's rule decides the next one.
        Ok(Ran::WaitsOn(..)) if matches!(f.origin, Origin::Work { .. }) => {
            let r = Refusal::new(
                words::WORK_ENTRY_GUARDED,
                format!(
                    "the entry {} of a kind of work would wait on an inner act that is held; a try ends in one commit",
                    judged.verb.name
                ),
            );
            return refuse(gate, &f, Some(&judged), r, Stage::Body, times);
        }
        Ok(Ran::WaitsOn(..)) if matches!(f.origin, Origin::Asked { .. }) => {
            let r = Refusal::new(
                words::PORT_FILL_GUARDED,
                format!(
                    "the entry {} that fills a core port would wait on an inner act that is held; a port's answer ends in one commit",
                    judged.verb.name
                ),
            );
            return refuse(gate, &f, Some(&judged), r, Stage::Body, times);
        }
        Ok(Ran::WaitsOn(inner, random, awaited, program_answer)) => {
            if let Err(r) = session_evidence::forbid_hold_with_secret(gate, &judged) {
                return refuse(gate, &f, Some(&judged), r, Stage::Body, times);
            }
            let active_cut = match run_cut::cut_for(&read, &f) {
                Ok(active) => active,
                Err(r) => return refuse(gate, &f, Some(&judged), r, Stage::Body, times),
            };
            if active_cut.is_none()
                && matches!(
                    f.origin,
                    Origin::Nested {
                        carried: Some(_),
                        ..
                    }
                )
            {
                let r = Refusal::new(
                    core_gate_read::carry::words::CARRY_WOULD_HOLD,
                    "a forward cannot park waiting on an inner ask",
                );
                return refuse(gate, &f, Some(&judged), r, Stage::Body, times);
            }
            return waiting::keep(
                gate,
                &f,
                &judged,
                inner,
                random,
                awaited,
                program_answer,
                times,
            );
        }
        // The encryption switch: a seal that must wait for the policy parks its act; it is never refused for good.
        Err(r) if waiting::parks_for_policy(&f, &judged, &r) => {
            if let Err(r) = session_evidence::forbid_hold_with_secret(gate, &judged) {
                return refuse(gate, &f, Some(&judged), r, Stage::Body, times);
            }
            return waiting::park_for_policy(gate, &f, &judged, times);
        }
        Err(r) => return refuse(gate, &f, Some(&judged), r, Stage::Body, times),
    };
    finish_to_the_end(gate, &f, &judged, out, notes, times, asked)
}

/// The ruling ERASE-WAIT for the CLASS: an act of the class `checkin.class.erase`, a pack's as well as the core's,
/// lands with its entry in the vault's activity in the same commit. A core body that names what it erased (a person,
/// the whole vault) joins its own entry, and an entry already written for the act (at its ask) stays: neither is
/// written again. Any other act of the class gets one naming the first row its batch deletes, else the first it
/// writes; an act that changes no row writes none. It adds nothing to an act of another class.
fn with_erase_entry(batch: Batch, judged: &Judged, view: &dyn View) -> Batch {
    use core_rows::store::Want;
    let core_pack_api::Access::Write { class, .. } = &judged.verb.access else {
        return batch;
    };
    let cx = judged.context();
    let key = core_checkin::erase_entry_key(cx.act);
    let joined = view.get(&key).is_some()
        || batch
            .wants
            .iter()
            .any(|w| matches!(w, Want::Put(d) if d.key == key));
    if *class != core_checkin::classes::ERASE || joined {
        return batch;
    }
    let deleted = batch.wants.iter().find_map(|w| match w {
        Want::Delete(row) => Some(row.clone()),
        _ => None,
    });
    let written = || {
        batch.wants.iter().find_map(|w| match w {
            Want::Put(d) => Some(d.key.clone()),
            _ => None,
        })
    };
    let Some(row) = deleted.or_else(written) else {
        return batch;
    };
    let entry = core_checkin::EraseEntry {
        by: cx.actor,
        verb: judged.verb.name.clone(),
        at: cx.at,
        what: core_checkin::Erased::Row(row),
    };
    batch.and(core_checkin::record_erase(
        &entry,
        cx.act,
        None,
        core_vault::log::log_place(),
    ))
}

/// Where and when a move of Check-in is made.
fn here(gate: &Gate, times: Times) -> Here {
    Here {
        machine: gate.machine,
        copy: gate.copy.storage,
        now: times.authority,
    }
}

/// The hold of an act, taken before the act is called: the tick's firing of a job declared paid (card T17), whose
/// work is claimed only with its hold (LN-4). The act is admitted as [`run`] admits it and goes through the door's
/// own steps up to the hold ([`to_the_hold`]): an act a hook refuses holds nothing, and one that would wait for an
/// ask is refused with a word of its own before any hold. Its hold is then committed by [`hold_money`]; the act's
/// own run finds that hold (LN-6: one held per act). A repeat of an act that landed takes nothing: its hold was
/// taken, and spent, when it first ran. The answer says whether the hold was taken NOW: the caller may give back
/// only a hold it took itself, never one it found.
pub(crate) fn hold_before(
    gate: &mut Gate,
    req: CallReq,
    origin: Origin,
    times: Times,
) -> Result<bool, Refusal> {
    let mut f = match admit(gate, req, origin, FirstProof::default(), times) {
        Ok(flight) => flight,
        Err(Turned {
            answer: CallAnswer::Refused { refusal, .. },
            ..
        }) => return Err(refusal),
        Err(_) => return Ok(false),
    };
    let read = gate.read_state(times);
    let (mut judged, _, _) = to_the_hold(gate, &read, &mut f).map_err(|e| match e {
        HoldStop::Stopped((r, ..)) => r,
        HoldStop::Shortfall(sf) => sf.refusal,
    })?;
    if matches!(judged.wait, Waits::Ask { .. }) {
        let why = format!(
            "the paid job {} would wait for an ask; nothing is held on a line for a firing that waits, and it does not fire",
            judged.verb.name
        );
        return Err(Refusal::new(words::PAID_FIRING_WOULD_WAIT, why));
    }
    match hold_money(gate, &read, &mut f, &mut judged, times)? {
        Funding::Ready(taken) => Ok(taken),
        Funding::Stopped(CallAnswer::Refused { refusal, .. }) => Err(refusal),
        Funding::Stopped(_) => unreachable!("a refusal never admits a job"),
    }
}

opened! {
/// A local batch's precondition, obtained only by matching the act's entry header.
pub struct ExactGrants(Vec<Id>);
}

impl ExactGrants {
    fn changed() -> Refusal {
        Refusal::new(crate::words::POWER_ENDED, "the act's Grants do not match")
    }

    pub fn at_entry(expected: &[Id], under: &[Id]) -> Result<Self, Refusal> {
        if expected != under {
            return Err(Self::changed());
        }
        Ok(Self(expected.to_vec()))
    }

    pub fn at_write(
        &self,
        held: Option<&[Id]>,
        under: impl IntoIterator<Item = Id>,
    ) -> Result<(), Refusal> {
        if held.is_some_and(|ids| ids != self.0) || !self.0.iter().copied().eq(under) {
            return Err(Self::changed());
        }
        Ok(())
    }
}

/// What a body answered, with what the Gate made of it.
pub(crate) struct BodyOut {
    output: Vec<u8>,
    /// None only when no exact basis was requested. Some can bind an empty basis.
    exact_grants: Option<ExactGrants>,
    batch: Batch,
    /// The core verb's drafts, signed in order, each chained to the one before.
    acts: Vec<SignedAct>,
    /// The outside requests a pack's body collected through `call_port`, or the Gate's step of a
    /// core verb made (a secret's use).
    outside: Vec<crate::effect::OutsideRequest>,
    /// The expectations that bind a pack's port calls to the catalogue rows they were admitted on
    /// (`nested::GateCalls::finish`), and a row of the Gate's own that a core step keeps (the sealed image of a
    /// hand-over); joined to the act's commit apart from the body's batch, so the check of a body's rows does not
    /// read them as the body's own.
    bound: Batch,
    /// Pre-stamped ops produced by the Gate's own move (e.g. `memory.open_held`), joined into
    /// `CommitPlan.arrived` apart from `batch` so body-batch invariants remain untouched.
    gate_ops: Vec<core_rows::store::Op>,
    shown: Vec<core_scope::audience::Shown>,
    /// What the view proved of the rows it served and of every source of their words (SC26): the
    /// audience is bound over this, and an unproved source binds the answer for nobody.
    sources: core_scope::reader::Sources,
    /// Every row the body's view gave out, with its version and the part served: what Run's record
    /// of a try keeps (`served_to_the_try`, in the step's own commit) and its read coverage is
    /// summed from.
    served: Vec<crate::types::ServedRow>,
    /// Objective 52: the rows of `served` that a search, a walk or a sum only weighed (`NarrowedView::weighed`), and of
    /// a peer's answer each row it does not say it handed ([`shallow_read`]): no use of them. Every other row of
    /// `served` was handed to the body whole, a use ([`crate::tier_of::fed`]).
    weighed: BTreeSet<RowKey>,
    /// The keys the act's inner acts read ([`InnerRead`]); `sources` holds their sources too.
    read_inside: Vec<RowKey>,
    /// What a pack's body said its try was asked to read; a core verb says nothing.
    asked: Vec<AskedToRead>,
    /// What the Gate does once the commit landed (a ticket spent against its proof).
    after: hands::After,
    /// The parts a pack's body staged (need G3), by hash. Their bytes are in the Store's staging, sealed; the commit
    /// binds those its batch uses, and an act that is refused, held or kept waiting, or whose batch uses none of
    /// them, leaves no byte of them anywhere once it ends (`go_on`).
    staged: nested::Staged,
    /// The body, or an inner act of it, read large bytes (need G3): the act keeps no answer, whatever its verb says.
    read_bytes: bool,
    /// The jobs of its own a pack's body arms and disarms with this act (need G81).
    arms: Vec<core_pack_api::ArmMove>,
    /// The work of its own kinds a pack's body enqueues with this act, and the next move of a try's entry (need G4).
    work: Vec<core_pack_api::EnqueueWork>,
    /// Need MQ-N2: the rows pieces of `work` are about.
    work_about: Vec<core_pack_api::WorkAbout>,
    /// Source rows a recorded read (`VerbDecl::logged_in`) names for its log row's lineage.
    logged_from: Vec<RowKey>,
    next: core_pack_api::NextMove,
    /// What Memory's moves made for a pack's body in this act (`view::MadeByMemory`); a core verb's is empty.
    made: crate::view::MadeByMemory,
    /// The declared word a pack's body says its done act's receipt ends in (`Answer::ends_in`).
    ends_in: Option<Name>,
    /// Need N4: the model and the kit a pack's body named with its answer (`Answer::served_by_model`, `Answer::handed_kit`).
    named: made_with::Named,
    /// Needs WEB-N2 and G21: whether the body was handed a paid read's answer, and the cost it stated (`Answer::cost`).
    paid: paid::Paid,
    /// The served floor (decision D4): the meet of the readers fields of every row the body's view served, at the
    /// serve, and of every inner act's floor. Absent when nothing held was served.
    floor: Option<core_rows::readers::Readers>,
    /// Whether this act or an inner act served a held row through a cross-pack helper.
    held_from_helper: bool,
    /// Write-side producer observations collected from `CoreCalls::note_run_fact` during this run.
    run_facts: Vec<core_pack_api::run_evidence::ProducerFact>,
    /// True when the body performed a Memory word/vector search (`memory.search`, `notes.find`, etc.).
    searched: bool,
    /// True when a shallow copy answered a search offline from its local rows only.
    partial: bool,
}

/// How a body's run ended, when it did not refuse.
enum Ran {
    Answered(BodyOut),
    /// The body cannot finish before the held inner act is decided (`Answer::waits_on`).
    /// With the seed of the random bytes its body drew, kept with the waiting act.
    WaitsOn(
        HeldId,
        [u8; 32],
        Option<waiting::Awaited>,
        Option<(CallId, waiting::Handed)>,
    ),
}

/// For a firing of a job declared `runs_armers_program`: the armer and pinned program row recorded
/// on its in-flight due row by the Gate at arming time. `None` for every other act.
fn armers_program_of(read: &ReadState, f: &Flight) -> Option<nested::ArmersProgram> {
    let Origin::Job { pack, job, .. } = &f.origin else {
        return None;
    };
    let _decl = read
        .tables
        .jobs
        .declared(job)
        .filter(|d| &d.owner == pack && d.what.runs_armers_program)?;
    let about = core_pack_api::armed_about(&f.input).ok()?;
    let due_key = core_schedule::due_key_about(job, &about).row_key();
    let due_row = read
        .snapshot
        .get(&due_key)
        .and_then(|row| core_schedule::DueRow::from_row(&row))?;
    let armer = due_row.armed_by()?.who;
    let program = due_row.program()?.clone();
    Some(nested::ArmersProgram {
        job: job.clone(),
        armer,
        program,
        started_at: due_row.started_at(),
    })
}

/// Borrows `batch` as a write probe, or clones it combined with `bound` and `gate_ops`.
fn body_write_batch<'a>(
    batch: &'a Batch,
    bound: &Batch,
    gate_ops: &[core_rows::store::Op],
) -> std::borrow::Cow<'a, Batch> {
    if gate_ops.is_empty() && bound.wants.is_empty() && bound.uses.is_empty() {
        return std::borrow::Cow::Borrowed(batch);
    }
    let mut combined = batch.clone().and(bound.clone());
    for op in gate_ops {
        match op {
            core_rows::store::Op::Put { key, row } => {
                combined = combined.put(core_rows::store::Draft::new(
                    key.clone(),
                    row.kind.clone(),
                    row.place,
                    Vec::new(),
                ));
            }
            core_rows::store::Op::Delete { key } => {
                combined = combined.delete(key.clone());
            }
            _ => {}
        }
    }
    std::borrow::Cow::Owned(combined)
}

#[cfg(test)]
pub(crate) fn run_with_cut(
    gate: &mut Gate,
    req: CallReq,
    cut_ref: run_cut::RunCutRef,
    times: Times,
) -> CallAnswer {
    let from_outer = FromOuter {
        run_cut: Some(cut_ref),
        ..FromOuter::default()
    };
    match admit_with_outer(
        gate,
        req,
        Origin::Host,
        FirstProof::default(),
        None,
        from_outer,
        times,
    ) {
        Ok(flight) => through_the_door(gate, flight, times, &mut Vec::new()),
        Err(turned) => turned.answer,
    }
}

/// The Gate's own step for `memory.open_held`: validates the input frame and any active run cut,
/// plans the move through [`commit::plan_open_held`], and returns pre-stamped ops in `gate_ops`
/// beside atomic expectations, `memory.holders` deletion, and shared index upkeep in `bound`.
fn open_held_step(
    gate: &Gate,
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    times: Times,
) -> Result<BodyOut, Refusal> {
    if matches!(f.origin, Origin::Nested { .. }) {
        return Err(Refusal::new(
            core_gate_read::carry::words::DIRECT_ONLY,
            "memory.open_held may only be called directly, never from a nested pack call",
        ));
    }
    let frame = core_pack_api::read_input(&judged.verb, &judged.input.place, &f.input)?;
    let args: crate::core_body::part_a::memory::OpenHeldArgs = postcard::from_bytes(&frame.args)
        .map_err(|_| {
            Refusal::new(
                crate::core_body::part_a::words::INPUT_UNREADABLE,
                "the arguments of memory.open_held do not decode",
            )
        })?;
    if run_cut::spawn::is_blind_submitted(f.call) {
        return Err(Refusal::new(
            core_gate_read::carry::words::CARRY_ANSWER_NOT_KEPT,
            "a bound seat fill writes no rows",
        ));
    }
    let active_cut = run_cut::cut_for(read, f)?;
    if let Some(active) = &active_cut
        && active.is_dispatch_seat_fill(f)
    {
        return Err(Refusal::new(
            core_gate_read::carry::words::CARRY_ANSWER_NOT_KEPT,
            "a bound seat fill writes no rows",
        ));
    }
    let sight_view = active_cut
        .as_ref()
        .map(|active| run_cut::apply_sight(judged.view(read), Some(active)));
    if let Some(sight) = &sight_view
        && sight.get(&args.key).is_none()
    {
        return Err(Refusal::new(
            core_memory::words::NOT_SHOWN,
            "no such held row is shown to this caller",
        ));
    }
    if judged.readers.is_empty() {
        return Err(Refusal::new(
            crate::core_body::part_a::words::ACTOR_NOT_A_PERSON,
            "only a person (a holder or the Owner) may open a held row",
        ));
    }
    let caller_is_person = judged.actor.holder().person_id().is_some();
    let next_basis = commit::basis_of_next(gate, &f.call, ReceiptEnd::Applied);
    let all_readers: Vec<crate::view::Reader> = judged
        .readers
        .iter()
        .chain(&judged.audience.readers)
        .cloned()
        .collect();
    let plan = commit::plan_open_held(
        &read.snapshot,
        &read.tables.kinds,
        read.machine,
        next_basis,
        times.recording,
        judged.input.place,
        &all_readers,
        caller_is_person,
        &args,
    )?;
    if active_cut.is_some() && plan.opened {
        let mut probe = Batch::new();
        if let Some(old_row) = read.snapshot.get(&args.key) {
            probe = probe.put(core_rows::store::Draft::new(
                args.key.clone(),
                old_row.kind,
                old_row.place,
                Vec::new(),
            ));
        }
        for op in &plan.gate_ops {
            match op {
                core_rows::store::Op::Put { key, row } => {
                    probe = probe.put(core_rows::store::Draft::new(
                        key.clone(),
                        row.kind.clone(),
                        row.place,
                        Vec::new(),
                    ));
                }
                core_rows::store::Op::Delete { key } => {
                    probe = probe.delete(key.clone());
                }
                _ => {}
            }
        }
        probe = probe.and(plan.bound.clone());
        run_cut::check_body_writes(read, f, &probe)?;
        if let Some(sight) = &sight_view {
            for op in &plan.gate_ops {
                if let core_rows::store::Op::Put { key, .. } = op
                    && key != &args.key
                    && sight.get(key).is_none()
                {
                    return Err(Refusal::new(
                        core_memory::words::NOT_SHOWN,
                        "a companion of this held row is outside the active run sight",
                    ));
                }
            }
            if args.key.table == core_rows::memory::TABLE_ENTITY
                && let Some(id) = Id::from_stored(&args.key.key)
            {
                for (dkey, _) in
                    core_memory::document_rows(&read.snapshot, core_rows::memory::EntityId(id))
                {
                    if sight.get(&dkey).is_none() {
                        return Err(Refusal::new(
                            core_memory::words::NOT_SHOWN,
                            "a document edit of this held entity is outside the active run sight",
                        ));
                    }
                }
            }
        }
    }
    let output = plan.output();
    Ok(BodyOut {
        output,
        exact_grants: None,
        batch: Batch::new(),
        acts: Vec::new(),
        outside: Vec::new(),
        bound: plan.bound,
        gate_ops: plan.gate_ops,
        shown: Vec::new(),
        sources: core_scope::reader::Sources::Proved(Vec::new()),
        served: Vec::new(),
        weighed: BTreeSet::new(),
        read_inside: Vec::new(),
        asked: Vec::new(),
        after: hands::After::Nothing,
        staged: Default::default(),
        read_bytes: false,
        arms: Vec::new(),
        work: Vec::new(),
        work_about: Vec::new(),
        logged_from: Vec::new(),
        next: Default::default(),
        made: Default::default(),
        ends_in: None,
        named: Default::default(),
        paid: Default::default(),
        floor: None,
        held_from_helper: false,
        run_facts: Vec::new(),
        searched: false,
        partial: false,
    })
}

fn versions_beside_step(read: &ReadState, judged: &Judged, f: &Flight) -> Result<BodyOut, Refusal> {
    let frame = core_pack_api::read_input(&judged.verb, &judged.input.place, &f.input)?;
    let args: crate::core_body::part_b::replica_versions::VersionsBesideArgs =
        postcard::from_bytes(&frame.args).map_err(|_| {
            Refusal::new(
                crate::core_body::part_a::words::INPUT_UNREADABLE,
                "the arguments of replica.versions_beside do not decode",
            )
        })?;
    let active_cut = run_cut::cut_for(read, f)?;
    let sight_view = active_cut
        .as_ref()
        .map(|active| run_cut::apply_sight(judged.view(read), Some(active)));
    let all_readers: Vec<crate::view::Reader> = judged
        .readers
        .iter()
        .chain(&judged.audience.readers)
        .cloned()
        .collect();
    let seen = crate::core_body::part_b::replica_versions::read_versions_beside(
        &read.snapshot,
        &read.tables,
        &all_readers,
        judged.input.place,
        &args,
        |key, row| {
            sight_view
                .as_ref()
                .is_none_or(|s| s.run_sight_admits_row(key, row))
        },
    );
    let output = postcard::to_allocvec(&seen).expect("VersionsBesideSeen encodes");
    Ok(BodyOut {
        output,
        exact_grants: None,
        batch: Batch::new(),
        acts: Vec::new(),
        outside: Vec::new(),
        bound: Batch::new(),
        gate_ops: Vec::new(),
        shown: Vec::new(),
        sources: core_scope::reader::Sources::Proved(Vec::new()),
        served: Vec::new(),
        weighed: BTreeSet::new(),
        read_inside: Vec::new(),
        asked: Vec::new(),
        after: hands::After::Nothing,
        staged: Default::default(),
        read_bytes: false,
        arms: Vec::new(),
        work: Vec::new(),
        work_about: Vec::new(),
        logged_from: Vec::new(),
        next: Default::default(),
        made: Default::default(),
        ends_in: None,
        named: Default::default(),
        paid: Default::default(),
        floor: None,
        held_from_helper: false,
        run_facts: Vec::new(),
        searched: false,
        partial: false,
    })
}

fn settle_versions_step(
    gate: &Gate,
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    times: Times,
) -> Result<BodyOut, Refusal> {
    let frame = core_pack_api::read_input(&judged.verb, &judged.input.place, &f.input)?;
    let args: crate::core_body::part_b::replica_versions::SettleVersionsArgs =
        postcard::from_bytes(&frame.args).map_err(|_| {
            Refusal::new(
                crate::core_body::part_a::words::INPUT_UNREADABLE,
                "the arguments of replica.settle_versions do not decode",
            )
        })?;
    if run_cut::spawn::is_blind_submitted(f.call) {
        return Err(Refusal::new(
            core_gate_read::carry::words::CARRY_ANSWER_NOT_KEPT,
            "a bound seat fill writes no rows",
        ));
    }
    let active_cut = run_cut::cut_for(read, f)?;
    if let Some(active) = &active_cut
        && active.is_dispatch_seat_fill(f)
    {
        return Err(Refusal::new(
            core_gate_read::carry::words::CARRY_ANSWER_NOT_KEPT,
            "a bound seat fill writes no rows",
        ));
    }
    let sight_view = active_cut
        .as_ref()
        .map(|active| run_cut::apply_sight(judged.view(read), Some(active)));
    let next_basis = commit::basis_of_next(gate, &f.call, ReceiptEnd::Applied);
    let all_readers: Vec<crate::view::Reader> = judged
        .readers
        .iter()
        .chain(&judged.audience.readers)
        .cloned()
        .collect();
    let plan = commit::plan_settle_versions(
        &read.snapshot,
        &read.tables,
        read.machine,
        next_basis,
        times.recording,
        &all_readers,
        Some(judged.power.place),
        &args,
        |key, row| {
            sight_view
                .as_ref()
                .is_none_or(|s| s.run_sight_admits_row(key, row))
        },
    )?;
    if active_cut.is_some() {
        let mut probe = Batch::new();
        for op in &plan.gate_ops {
            if let core_rows::store::Op::Put { key, row } = op {
                probe = probe.put(core_rows::store::Draft::new(
                    key.clone(),
                    row.kind.clone(),
                    row.place,
                    Vec::new(),
                ));
            }
        }
        probe = probe.and(plan.bound.clone());
        run_cut::check_body_writes(read, f, &probe)?;
    }
    let output = plan.output();
    Ok(BodyOut {
        output,
        exact_grants: None,
        batch: Batch::new(),
        acts: Vec::new(),
        outside: Vec::new(),
        bound: plan.bound,
        gate_ops: plan.gate_ops,
        shown: Vec::new(),
        sources: core_scope::reader::Sources::Proved(Vec::new()),
        served: Vec::new(),
        weighed: BTreeSet::new(),
        read_inside: Vec::new(),
        asked: Vec::new(),
        after: hands::After::Nothing,
        staged: Default::default(),
        read_bytes: false,
        arms: Vec::new(),
        work: Vec::new(),
        work_about: Vec::new(),
        logged_from: Vec::new(),
        next: Default::default(),
        made: Default::default(),
        ends_in: None,
        named: Default::default(),
        paid: Default::default(),
        floor: None,
        held_from_helper: false,
        run_facts: Vec::new(),
        searched: false,
        partial: false,
    })
}

/// Keys among `served_keys` that currently have at least one version beside visible to `readers`.
/// Costs ONE probe of an empty table when nothing stands beside in the vault.
pub(super) fn versions_beside_for_served(
    snapshot: &core_store::Snapshot,
    tables: &core_pack::Tables,
    readers: &[crate::view::Reader],
    judged: &Judged,
    served_keys: &[RowKey],
) -> Vec<RowKey> {
    if served_keys.is_empty()
        || snapshot
            .scan_range(&core_replica::TABLE_VERSION_BESIDE, &[], None, 1)
            .is_empty()
    {
        return Vec::new();
    }
    let unique: BTreeSet<&RowKey> = served_keys.iter().collect();
    let mut marked = Vec::new();
    for key in unique {
        if core_replica::versions_beside::is_versions_beside_table(&key.table) {
            continue;
        }
        let beside = core_replica::versions_beside::read_beside(snapshot, key);
        if beside.iter().any(|(vb_key, _, vrow)| {
            let pack_undeclared = tables.kinds.owner_of(&vrow.kind) == Some(&judged.owner)
                && tables
                    .kinds
                    .get(&vrow.kind)
                    .is_some_and(|k| k.readers.is_undeclared());
            let judged_place = pack_undeclared.then_some(judged.input.place);
            crate::view::version_readable_by(
                snapshot,
                tables,
                readers,
                key,
                vb_key,
                vrow,
                judged_place,
            )
        }) {
            marked.push(key.clone());
        }
    }
    marked
}

fn port_facts<'a>(
    read: &'a ReadState,
    f: &'a Flight,
    judged: &'a Judged,
    active_cut: Option<&'a run_cut::ActiveCut>,
    cx: &core_pack_api::ActContext,
    view: &'a crate::view::NarrowedView,
) -> Box<nested::PortFacts<'a>> {
    // Card T12: what the body's port calls are judged and recorded with: the operations the verb declared, the
    // route the act was judged on, the rows its view served so far, and the act as its commits name it.
    let own_work = matches!(judged.wait, Waits::Go(GoBasis::StandingGrant));
    let in_outcome = matches!(f.origin, Origin::Outcome { .. }) || f.from_outer.in_outcome;
    // Who a fill started by this body asks again, and for what: the holders this act was judged under and its
    // power; an act that is itself a fill hands on what it was handed (its own power is its filler's alone).
    let on_the_way = match &f.origin {
        Origin::Nested {
            fills: Some(fill), ..
        } => fill.on_the_way.clone(),
        _ => crate::types::OnTheWay {
            asked: judged.power.asked.clone(),
            power: judged.power.power.clone(),
            reach: judged.power.reach,
        },
    };
    // The audience an inner act started by this body is narrowed by: this act's own, and what it carried itself.
    let mut audience = judged.audience.named(read.times.authority);
    if let Origin::Nested {
        audience: carried, ..
    } = &f.origin
    {
        audience.extend(carried.iter().copied());
    }
    let mut proved_destination_places = f.from_outer.proved_destination_places.clone();
    if judged.verb.shows_to != core_pack_api::ShownTo::Caller
        && !proved_destination_places.contains(&judged.input.place)
    {
        proved_destination_places.push(judged.input.place);
    }
    let people_read = std::cell::OnceCell::new();
    let cover_run_sight = std::cell::OnceCell::new();
    Box::new(nested::PortFacts {
        act: f.header(judged.input.place, judged.under()),
        clock_enrolled: wake_clock_enrolled(cx.place, &cx.settings),
        declared: if matches!(
            f.row.body,
            VerbBody::Sandboxed { .. } | VerbBody::Wasm { .. }
        ) {
            // The Gate, not the guest, drives these two operations. A sandbox has
            // no port API, even if its declaration lists other operations.
            use core_pack_api::{PortCall, runner};
            vec![
                PortCall::new(runner::PORT, runner::START),
                PortCall::new(runner::PORT, runner::RESUME),
            ]
        } else {
            judged.verb.ports.clone()
        },
        route: judged.audience.route.clone(),
        shown: Box::new(move || view.shown()),
        read: Box::new(move || {
            view.served()
                .into_iter()
                .map(|served| (served.key, served.version))
                .collect()
        }),
        gives: Box::new(move |key| view.get(key).is_some()),
        own_work,
        in_outcome,
        on_the_way,
        audience,
        proved_destination_places,
        memory: view.memory_admitting(crate::memory_door::ImportFacts {
            machine: read.machine,
            owners: read.folded.owners().iter().map(|owner| owner.0).collect(),
            judged: judged.verb.power.clone(),
            by_a_body: matches!(f.origin, Origin::Nested { .. }),
            // Judged only where a text kept for the Owners is in force at all, so no other act pays for it.
            decides_owners_texts: read
                .tables
                .texts
                .all()
                .any(|(_, shipped)| shipped.owner_only)
                && crate::judge::holds_act_power_at_vault(
                    read,
                    &f.actor.holder(),
                    &core_pack::verbs::ACCEPT_UPGRADE_POWER,
                )
                && f.for_whom.is_none_or(|fw| {
                    fw == f.actor.holder()
                        || crate::judge::holds_act_power_at_vault(
                            read,
                            &fw,
                            &core_pack::verbs::ACCEPT_UPGRADE_POWER,
                        )
                }),
        }),
        owners: Box::new(move || read.folded.owners().iter().map(|owner| owner.0).collect()),
        cover: f
            .resumed
            .as_ref()
            .and_then(|(held, _)| held::Cover::of(held, judged, &f.origin))
            .or_else(|| {
                f.from_outer
                    .cover
                    .clone()
                    .filter(|_| f.from_outer.covered.get())
            }),
        hold: f.hold,
        pricing: match &judged.verb.money {
            Some(core_pack_api::MoneyOut {
                quote: core_pack_api::Quote::Setting { key, .. },
                ..
            }) => cx.settings.get(key).map(|v| (key.clone(), v.clone())),
            _ => None,
        },
        pack_holds_people_read: Box::new(move || {
            *people_read.get_or_init(|| pack_holds_people_read(read, judged))
        }),
        artifact_file_place: Box::new(move |file, version| {
            readable_artifact_file_for_pack(read, judged, f, active_cut, view, file, version)
        }),
        readers_cover_place: Box::new(move |place| {
            let run_sight =
                cover_run_sight.get_or_init(|| active_cut.map(run_cut::ActiveCut::run_sight));
            judge::effective_readers_cover_place_under_sight(
                &judged.readers,
                &judged.audience.readers,
                run_sight.as_ref(),
                place,
            )
        }),
    })
}

#[allow(clippy::too_many_arguments)]
fn declared_core_body(
    gate: &dyn Authority,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    view: &crate::view::NarrowedView,
    active_cut: Option<&run_cut::ActiveCut>,
    deadline_ms: Option<u64>,
    body: crate::types::CoreVerbFn,
    facts: &CoreFacts<'_>,
) -> Result<crate::types::CoreAnswer, Refusal> {
    let verb = &judged.verb.name;
    let cx = judged.context();
    Ok(if *verb == crate::core_body::part_b::vault::RECEIPTS {
        // Seek the Owner's page by index without marking receipt heads as served; under a cut, stay inside view.
        let receipt_view: &dyn View = if active_cut.is_some() {
            view
        } else {
            &read.snapshot
        };
        crate::core_body::part_b::vault::receipts(&cx, receipt_view, &f.input, facts)?
    } else if *verb == crate::core_body::part_a::memory::SEARCH {
        // The wait for the embedder takes at most half of the frame's deadline: the reads behind it need time too.
        let within_ms = deadline_ms.map_or(u64::MAX, |ms| ms / 2);
        let embed = |question: &str| gate.question_vector(cx.place, question, within_ms);
        crate::core_body::part_a::memory::search_by_meaning(&cx, view, &f.input, embed)?
    } else if *verb == crate::core_body::part_a::memory::VECTOR_STATUS {
        let bound = gate.bound_index_space();
        crate::core_body::part_a::memory::vector_status(view, bound)
    } else if let Some(face) = face_body(verb) {
        let file_packs = file_packs_shown(read, judged, active_cut);
        let may_read =
            |verb: &Name, place| may_read_file_for(read, judged, f, active_cut, verb, place);
        face(
            &cx,
            view,
            &read.snapshot,
            Some(&file_packs),
            &may_read,
            &f.input,
            facts,
        )?
    } else {
        body(&cx, view, &f.input, facts)?
    })
}

/// Display lists only. Removing a row may remove an entry or its description, never an
/// authority check, a negative fact, or one side of a roster intersection.
/// Includes `memory.read_row` and `memory.search` so TK1's `TABLE_DOCUMENT` reads also honor the full audience (H-6).
const CORE_LISTS_OF_ROWS: [Name; 3] = [
    crate::core_body::part_a::scope::READ_ROOMS,
    crate::core_body::part_a::memory::READ_ROW,
    crate::core_body::part_a::memory::SEARCH,
];

/// Filter these reads before recording rows for a nested act's audience. A room
/// directory read as the viewer also checks the caller even without a destination.
fn lists_only_rows_its_audience_sees(f: &Flight, judged: &Judged) -> bool {
    matches!(&f.origin, Origin::Nested { audience, .. }
        if !audience.is_empty()
            || (judged.verb.name == crate::core_body::part_a::scope::READ_ROOMS
                && nested::view_read::in_view_read()))
        && matches!(f.row.body, VerbBody::Core(_))
        && CORE_LISTS_OF_ROWS.contains(&judged.verb.name)
}

fn body_view(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    active_cut: Option<&run_cut::ActiveCut>,
    public_places: &[Place],
) -> crate::view::NarrowedView {
    let mut view = run_cut::apply_sight(judged.view(read), active_cut);
    if lists_only_rows_its_audience_sees(f, judged) {
        view = view.core_rows_seen_by_every_reader();
    }
    if nested::view_read::in_view_read() {
        let outer_audience = match &f.origin {
            Origin::Nested { audience, .. } => audience.as_slice(),
            _ => &[],
        };
        let disclosure = nested::view_read::build_viewer_disclosure(
            read,
            public_places,
            &judged.power.role_table,
            &judged.power.holders,
            outer_audience,
            &f.from_outer.proved_destination_places,
            &judged.input.place,
            judged.verb.shows_to != core_pack_api::ShownTo::Caller,
            &judged.input.audience,
            judge::disclosure_profile_in_force(read),
            judged.actor.holder().id,
        );
        view = view.with_viewer_disclosure(disclosure);
    }
    if let Some(heard_rows) = f.effective_heard_rows()
        && !heard_rows.is_empty()
    {
        let map = heard_rows
            .iter()
            .map(|h| (h.key.clone(), h.clone()))
            .collect();
        view = view.with_heard_rows(map);
    }
    view
}

/// The body, with no lock held: the view is a snapshot of its own; the Gate holds `&mut` only so
/// that a pack's body can enter `call` again through its `CoreCalls`.
fn run_body(gate: &mut Gate, f: &Flight, judged: &Judged, times: Times) -> Result<Ran, Refusal> {
    run_body_with_input(gate, f, judged, times, &f.input)
}

fn run_body_with_input(
    gate: &mut Gate,
    f: &Flight,
    judged: &Judged,
    times: Times,
    input: &[u8],
) -> Result<Ran, Refusal> {
    let (read, steps) = read_for_body(gate, f, times);
    let active_cut = run_cut::cut_for(&read, f)?;
    f.from_outer
        .body_began
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let view = body_view(&read, f, judged, active_cut.as_ref(), &gate.public_places);
    let cx = judged.context();
    let verb = &judged.verb.name;
    // The deadline the act's frame carries. A write has none: it would be made from a part of the rows it must read.
    let read_frame = (!judged.verb.is_write())
        .then(|| postcard::from_bytes::<core_pack_api::ActInput>(input).ok());
    let deadline_ms = read_frame.flatten().and_then(|frame| frame.deadline_ms);
    match &f.row.body {
        // TRIAL[gate-g6-6]: DESIGN.md 4.3 item 12 passes a verb whose body is not here to a machine that has it; passing on is not built, so it is reported as not available here.
        VerbBody::NotHere => Err(Refusal::new(
            crate::words::NOT_AVAILABLE_HERE,
            // A pack this build links under another declaration than the one in force: the refusal names the pack and
            // the Owner's one act that takes the linked declaration (row pack-accept-upgrade). When the vault holds a newer
            // declaration than this program links (a build before opens it again), the same act takes the linked one
            // back, and a program that links the version in force or a newer one serves the vault as it stands (row
            // pack-refusal-true).
            match gate.compiled.iter().find(|d| d.name == f.row.owner) {
                Some(linked) => match gate
                    .changed_packs()
                    .into_iter()
                    .find(|c| c.pack == linked.name)
                    .map(|c| c.in_force)
                    .filter(|v| *v > linked.version)
                {
                    Some(in_force) => format!(
                        "the pack {pack} is in force in this vault at {in_force}, newer than the declaration this program links ({pack} {version}), so {verb} does not run here: the Owner's pack.accept_upgrade of {pack} takes the linked declaration back, or a program that links {pack} {in_force} or newer serves the vault as it stands",
                        pack = linked.name,
                        version = linked.version
                    ),
                    None => format!(
                        "the pack {pack} is in force in this vault under another declaration than the one this program links ({pack} {version}), so {verb} does not run here: the Owner's pack.accept_upgrade of {pack} takes the linked declaration",
                        pack = linked.name,
                        version = linked.version
                    ),
                },
                None => format!(
                    "the body of {verb} is not on this machine; passing the act to a machine that has it is not built"
                ),
            },
        )),
        VerbBody::Core(body) => {
            if *verb == crate::core_body::part_b::checkin::ANSWER {
                crate::budget::check_reply(&read, &cx, &f.input)?;
                crate::meter::check_quote_reply(&read, f, judged, &cx, &f.input)?;
            }
            // A step of the Gate's in the body's place is the body to the step profile: each runs inside its span.
            let owner = || judge::proved_owner(&read, &f.actor);
            if *verb == crate::core_body::part_a::memory::OPEN_HELD {
                let step = || open_held_step(gate, &read, judged, f, times);
                return body_span(steps.as_ref(), owner, step).map(Ran::Answered);
            }
            if *verb == crate::core_body::part_b::replica_versions::VERSIONS_BESIDE {
                let step = || versions_beside_step(&read, judged, f);
                return body_span(steps.as_ref(), owner, step).map(Ran::Answered);
            }
            if *verb == crate::core_body::part_b::replica_versions::SETTLE_VERSIONS {
                let step = || settle_versions_step(gate, &read, judged, f, times);
                return body_span(steps.as_ref(), owner, step).map(Ran::Answered);
            }
            if let Some(route) = hands::route_of(verb, read.folded.rooted) {
                let step = || hands::run(gate, route, *body, &read, judged, f, times);
                return body_span(steps.as_ref(), owner, step).map(Ran::Answered);
            }
            let signer = sign::acting_key(gate, &read, &judged.actor);
            let parent_fields = crate::tables::parent_fields(gate, &read.tables);
            let facts = CoreFacts {
                folded: &read.folded,
                tables: &read.tables,
                machine: read.machine,
                copy: read.copy,
                times,
                signer,
                large_bytes_of: &|key| read.snapshot.blobs_of_row(key),
                children_in_vault: &|key, field| {
                    core_memory::children_of(&read.snapshot, key, field)
                },
                live_held_of: &|row| core_pack::catalogue::live_held(&read.snapshot, row),
                called_by: f.from_outer.by_pack.as_ref(),
                parent_fields: &parent_fields,
                grant_basis: judged.power.grant_basis.clone(),
                heard_rows: f.effective_heard_rows(),
                person_labels_of: &|person| crate::types::person_labels_of(&read.snapshot, person),
            };
            if let (Some(ms), Some(clock)) = (deadline_ms, gate.ports.step_clock()) {
                let end = clock().saturating_add(ms.saturating_mul(1_000));
                view.end_reads_at(clock, end);
            }
            // Check-in judges whose answer counts by the strength of the proof the Gate took (CK-2, card
            // T10): a holder's key counts only when the caller proved a key. The declared body is the
            // same call with the weakest strength.
            Step::PackBody.begins(steps.as_ref().filter(|_| owner()));
            let ran: Result<Ran, Refusal> = (|| {
                let mut answer = if *verb == crate::core_body::part_b::checkin::ANSWER {
                    crate::core_body::part_b::checkin::answer_proved(
                        hands::strength_of(&judged.actor),
                        &cx,
                        &view,
                        &f.input,
                        &facts,
                    )?
                } else if *verb == crate::core_body::part_b::checkin::OPEN_SUDO {
                    crate::core_body::part_b::checkin::open_sudo_proved(
                        hands::strength_of(&judged.actor),
                        &cx,
                        &view,
                        &f.input,
                        &facts,
                    )?
                } else if *verb == crate::core_body::part_b::machine::RETIRE_KEY_RECORD {
                    // The door of a retirement reads every registration of the vault, whatever the caller's view shows:
                    // "no live capsule names the record" is a fact of the whole inventory.
                    crate::core_body::part_b::machine::retire_key_record(
                        &cx,
                        &read.snapshot,
                        &f.input,
                        &facts,
                    )?
                } else if *verb == core_pack::verbs::ACCEPT_NON_WIDENING_UPGRADES {
                    let bodies: Vec<core_pack_api::Pin> =
                        gate.bodies.iter().map(|b| b.pin()).collect();
                    let requires_batch_once = facts.grant_basis().once_ask().is_some()
                        || judged.power.is_proposal_grant();
                    let resolved_batch_once = if let Some((held_row, _)) = &f.resumed
                        && let Some(verified) =
                            pack_batch_once::read_verified_for_resumed(&read.snapshot, held_row)
                    {
                        if read.folded.rooted {
                            let matching_once = read
                                .folded
                                .once_yes
                                .for_ask(&held_row.ask)
                                .and_then(|entry| {
                                    (entry.spent_by.is_none()
                                        && !read.folded.has_batch_pack_once_spent(&entry.act)
                                        && !entry.yes.program
                                        && entry.yes.requester.0 == cx.actor.id
                                        && entry.yes.verb
                                            == core_pack::verbs::ACCEPT_NON_WIDENING_UPGRADES
                                        && entry.yes.target_digest == verified.target_digest())
                                    .then_some(entry.act)
                                });
                            match matching_once {
                                Some(once_id) => Some((Some(once_id), verified)),
                                None if requires_batch_once => {
                                    return Err(Refusal::new(
                                        crate::call::words::OWNER_ACCESS_CHANGED,
                                        "no live unspent signed checkin.once_yes authorizes this batch upgrade",
                                    ));
                                }
                                None => None,
                            }
                        } else if requires_batch_once {
                            Some((None, verified))
                        } else {
                            None
                        }
                    } else if requires_batch_once {
                        return Err(Refusal::new(
                            crate::call::words::OWNER_ACCESS_CHANGED,
                            "missing verified batch upgrade approval record",
                        ));
                    } else {
                        None
                    };
                    let batch_once_ctx = resolved_batch_once.as_ref().map(|(once_id, verified)| {
                        crate::core_body::part_a::pack::BatchOnceContext {
                            once_id: *once_id,
                            approved_pins: verified,
                        }
                    });
                    crate::core_body::part_a::pack::accept_non_widening_upgrades_with_once(
                        &cx,
                        &view,
                        &f.input,
                        &facts,
                        &gate.compiled,
                        &bodies,
                        batch_once_ctx.as_ref(),
                        |pack| crate::open::read_proved_catalogue_record(&read.snapshot, pack),
                        |over| pack_batch_once::rebuild_tables_for_batch(gate, &read, over),
                    )?
                } else {
                    declared_core_body(
                        gate,
                        &read,
                        f,
                        judged,
                        &view,
                        active_cut.as_ref(),
                        deadline_ms,
                        *body,
                        &facts,
                    )?
                };
                Step::CommitPrepare.begins(steps.as_ref());
                // Card T23-FIRST-KEY: a risky change a sudo mode let through moves the mode's last use, and the machine
                // signs the mode's mark right before the change, so the fold on every machine takes it in place of a key.
                if let Some((person, row, idle)) = sudo_used(&read, f, judged)? {
                    answer.batch = answer.batch.and(core_checkin::use_sudo(
                        &read.snapshot,
                        person,
                        times.authority,
                        idle,
                        core_vault::log::log_place(),
                    )?);
                    let mark = core_people::acts::SudoMark {
                        person,
                        opened_by_key: row.opened_by == core_checkin::ProofKind::HolderKey,
                        opened_at: row.opened_at,
                        last_use: row.last_use,
                    };
                    answer.acts.insert(
                        0,
                        crate::types::ActDraft {
                            kind: core_people::acts::KIND_SUDO_MARK,
                            payload: postcard::to_allocvec(&mark).expect("plain data encodes"),
                        },
                    );
                }
                let acts = sign::sign_drafts(gate, &read, &judged.actor, &answer.acts, times)?;
                // Card T13: the Grant a signed give of a catalogue move made is recorded against the hash it came with, in this commit.
                let batch =
                    crate::core_body::part_a::pack::signed_gives_came_with(answer.batch, &acts)
                        .and(last_uses_at_give(&read, &acts, times));
                let output = if *verb == crate::core_body::part_b::act_switch::SET_POWER
                    && !acts.is_empty()
                {
                    crate::core_body::part_b::act_switch::answer_after_signing(
                        &read,
                        &cx,
                        &view,
                        &f.input,
                        &facts,
                        &acts,
                        answer.output,
                    )?
                } else {
                    answer.output
                };
                Ok(Ran::Answered(BodyOut {
                    output,
                    exact_grants: None,
                    batch,
                    acts,
                    outside: Vec::new(),
                    bound: Batch::new(),
                    gate_ops: Vec::new(),
                    shown: view.shown(),
                    sources: view.sources(),
                    served: view.served(),
                    weighed: view.weighed(),
                    read_inside: Vec::new(),
                    asked: Vec::new(),
                    after: hands::After::Nothing,
                    staged: Default::default(),
                    read_bytes: false,
                    arms: Vec::new(),
                    work: Vec::new(),
                    work_about: Vec::new(),
                    logged_from: Vec::new(),
                    next: Default::default(),
                    made: Default::default(),
                    ends_in: None,
                    named: Default::default(),
                    paid: Default::default(),
                    floor: view.served_floor(),
                    held_from_helper: false,
                    run_facts: Vec::new(),
                    searched: *verb == crate::core_body::part_a::memory::SEARCH,
                    partial: view.reads_were_cut(),
                }))
            })();
            if ran.is_err() {
                record_view_read_inside(
                    gate,
                    f,
                    InnerRead {
                        served: view.served().into_iter().map(|s| s.key).collect(),
                        sources: view.sources(),
                        read_bytes: false,
                        floor: None,
                        held_from_helper: false,
                    },
                );
            }
            ran
        }
        VerbBody::Pack(_)
        | VerbBody::Sandboxed { .. }
        | VerbBody::Wasm { .. }
        | VerbBody::Organ { .. } => {
            // Only the declared program path uses the judgement without adding this pack.
            let holders = judged.power.holders.as_slice();
            let runs_caller_program =
                matches!(f.row.body, VerbBody::Pack(_)) && f.row.entry.runs_caller_program;
            // An inner act this act waited on and that was dropped is refused to the body with its word; one that
            // was applied is found done by the key of its call (GA-3). Neither starts a second act.
            let dropped = f.waited.as_ref().and_then(|w| {
                let word = w.inner_dropped.clone()?;
                Some((
                    w.inner,
                    Refusal::new(
                        word,
                        "the inner act this act waited on was dropped; its receipt says why",
                    ),
                ))
            });
            // An inner act this act waited on whose answer is not kept: handed to this run, once.
            let handed = f
                .waited
                .as_ref()
                .and_then(|w| Some((w.inner, w.handed.clone()?)));
            let ports = port_facts(&read, f, judged, active_cut.as_ref(), &cx, &view);
            // The calls of this body are made at the place the act was JUDGED at (a verb may read its place from its input), never at the raw place of the request.
            let (random, run) = (f.random_seed(gate), f.run_of_act(gate));

            let waiting_inner =
                waiting::verified_waiting_outer(&read, f, judged).and_then(|(waiting, version)| {
                    let args = postcard::from_bytes::<core_pack_api::ActInput>(input)
                        .ok()?
                        .args;
                    let outer_view =
                        waiting_outer_view(&read, judged, &waiting, active_cut.as_ref());
                    Some(nested::WaitingInner {
                        act: f.call.0,
                        actor: judged.actor.holder(),
                        for_whom: judged.for_whom,
                        place: judged.input.place,
                        verb: judged.verb.name.clone(),
                        args,
                        outer_verb: waiting.verb,
                        row_key: waiting_key(&waiting.inner),
                        row_version: version,
                        outer_view,
                    })
                });
            let lanes = session::run_of(gate, f);
            let agent_run = run_cut::agent_run_of(&read, f, active_cut.as_ref());
            let plain_carry = if active_cut.is_none() {
                run_cut::plain_carry_work_of(&read, f)
            } else {
                None
            };
            let outer_program_owner =
                nested::opening::OuterProgramOwner::from_outer(&read, f, judged);
            let armers_program = armers_program_of(&read, f);
            let program_answer_handed = f
                .waited
                .as_ref()
                .and_then(|w| waiting::read_waiting_program(&read.snapshot, &w.inner));
            let mut calls = nested::GateCalls::new(
                gate,
                judged.owner.clone(),
                f.call,
                f.request,
                holders,
                runs_caller_program,
                f.actor.carries(),
                f.for_whom,
                judged.input.place,
                times,
                dropped,
                handed,
                ports,
            );
            let fill_for_pack = match &f.origin {
                Origin::Nested {
                    fills: Some(fill), ..
                } => Some(fill.by_pack.clone()),
                _ => None,
            };
            calls
                .of_act(random, f.from_outer.by_pack.clone(), run)
                .filling_for(fill_for_pack)
                .in_try_of(f.work_of_try(), made_with::handed_on(&read.snapshot, f))
                .in_run(lanes)
                .with_run_cut(
                    active_cut.as_ref().map(run_cut::ActiveCut::reference),
                    plain_carry,
                    agent_run,
                )
                .with_contributors(&f.from_outer.contributors)
                .record_call_context_contributors(
                    &read,
                    f.actor.holder(),
                    f.call.0,
                    f.effective_heard_rows(),
                    &f.origin,
                )
                .with_frozen_run_bound(
                    f.from_outer
                        .frozen_run_bound
                        .as_ref()
                        .map(run_proposal::RunBoundMeta::for_nested),
                )
                .with_grant_basis(judged.power.grant_basis.clone())
                .with_waiting_inner(waiting_inner)
                .with_outer_program_owner(outer_program_owner)
                .with_heard_rows(
                    f.heard
                        .as_ref()
                        .map(|h| std::sync::Arc::new(h.rows.clone()))
                        .or_else(|| {
                            matches!(&f.origin, Origin::Job { .. })
                                .then(|| f.from_outer.heard_rows.clone())
                                .flatten()
                        }),
                )
                .with_armers_program(armers_program, program_answer_handed)
                .settled_by_an_answer(f.resumed.is_some())
                .with_settled_by(
                    f.resumed
                        .as_ref()
                        .and_then(|(held, _)| core_checkin::read_ask(&read.snapshot, held.ask).ok())
                        .and_then(|(ask, _)| ask.settlement)
                        .map(|s| s.by.into_iter().map(|p| p.0).collect())
                        .unwrap_or_default(),
                )
                .with_deadline(deadline_ms);
            let owner = || judge::proved_owner(&read, &f.actor);
            let called = || match &f.row.body {
                VerbBody::Pack(body) => body.call(verb, &cx, &view, input, calls.as_ref()),
                VerbBody::Sandboxed { code } => {
                    calls.run_sandboxed(&read, &judged.verb, *code, input)
                }
                VerbBody::Wasm { module } => calls.run_wasm(&read, &judged.verb, *module, input),
                VerbBody::Organ { build } => calls.run_organ(&read, &judged.verb, *build, input),
                _ => unreachable!("only pack bodies receive GateCalls"),
            };
            let answer = body_span(steps.as_ref(), owner, called);
            f.from_outer
                .drawn
                .set(calls.used_the_seed().then_some(random));
            let exact_grants = calls.take_exact_grants();
            f.from_outer.grant_mismatch.set(exact_grants.is_err());
            let answered = matches!(&answer, Ok(answered) if answered.waits_on.is_none());
            calls.end_guests(answered && exact_grants.is_ok());
            let carried_answer = calls.read_a_carried_answer();
            let paid_read = calls.made_a_paid_read();
            let run_facts = calls.take_run_facts();
            let program_answer = calls.take_program_answer();
            let stopped_inside = (nested::view_read::in_view_read()
                && matches!(f.origin, Origin::Nested { .. }))
            .then(|| calls.read_inside_if_stopped())
            .flatten();
            let (outside, bound, inside, staged, read_bytes) = match calls.finish() {
                Ok(finished) => finished,
                Err(r) => {
                    let (inside, read_bytes) = stopped_inside.unwrap_or_default();
                    record_view_read_inside_from_view(gate, f, &view, &inside, read_bytes);
                    return Err(r);
                }
            };
            let exact_grants = match exact_grants {
                Ok(grants) => grants,
                Err(r) => {
                    record_view_read_inside_from_view(gate, f, &view, &inside, read_bytes);
                    return Err(r);
                }
            };
            // Need G34: a step handed an answer ends with no word or text of its own, which its receipt and its try's
            // end would keep where the bridge's later step reads them.
            let answer = match answer {
                Err(_) if carried_answer => {
                    record_view_read_inside_from_view(gate, f, &view, &inside, read_bytes);
                    return Err(Refusal::new(
                        core_gate_read::carry::words::CARRY_ANSWER_NOT_KEPT,
                        "a step that was handed a forward's answer ends with no word or text of its own",
                    ));
                }
                Err(r) => {
                    record_view_read_inside_from_view(gate, f, &view, &inside, read_bytes);
                    return Err(clamp_outer_audience_refusal(
                        || {
                            crate::tables::disclosure_profile_in_force(
                                &gate.store.snapshot(),
                                &gate.tables.keys,
                            )
                        },
                        judged,
                        &view,
                        &inside,
                        times,
                        r,
                    ));
                }
                Ok(answer) => answer,
            };
            // Need G34, until the answer's way back is built (run 3; DESIGN-READING lines 7 and 12): a step that was
            // handed a forward's answer keeps nothing of it ([`keeps_nothing`]).
            if carried_answer && !keeps_nothing(&answer) {
                record_view_read_inside_from_view(gate, f, &view, &inside, read_bytes);
                return Err(Refusal::new(
                    core_gate_read::carry::words::CARRY_ANSWER_NOT_KEPT,
                    "a step that was handed a forward's answer writes no row, enqueues no work and answers nothing: the bridge keeps nothing of a carried answer",
                ));
            }
            let own_floor = view.served_floor();
            let floor = crate::types::served_floor(
                [],
                inside
                    .iter()
                    .map(|inner| inner.floor.as_ref())
                    .chain([own_floor.as_ref()]),
            );
            // The seam's `CHOICE[inner-call]`: nothing of this answer is applied; the act is kept waiting (`waiting::keep`).
            // The served floor, until run 3 stamps what a waiting act carries: an act served a held row does not wait.
            if answer.waits_on.is_some() && floor.is_some() {
                record_view_read_inside_from_view(gate, f, &view, &inside, read_bytes);
                return Err(commit::held_floor_not_carried("wait on an inner act"));
            }
            let named = outside
                .iter()
                .any(|r| crate::effect::broker::named::is_named_or_duplex(&r.request));
            if named {
                let key = crate::effect::IntentKey {
                    call: f.call,
                    number: 0,
                };
                if outside.len() != 1
                    || answer.waits_on.as_ref().map(|h| h.0) != Some(key.awaited().0)
                {
                    record_view_read_inside_from_view(gate, f, &view, &inside, read_bytes);
                    return Err(crate::meter::conflict());
                }
            }
            if let Some(held) = answer.waits_on {
                let held = HeldId(held.0);
                // MW-1: a body that waits on its own awaited send hands the requests on, to be journalled with the
                // commit that keeps it waiting, with what the journal records of them (as `write` does).
                let mut awaited = waiting::Awaited::of(f.call, &held, outside, || {
                    let above: &[(RowKey, Id)] = if let Origin::Nested { read, .. } = &f.origin {
                        read
                    } else {
                        &[]
                    };
                    let inside = inside
                        .iter()
                        .flat_map(|inner| inner.served.iter())
                        .filter_map(|key| {
                            read.snapshot
                                .get(key)
                                .map(|row| (key.clone(), row.version()))
                        });
                    JournalFacts {
                        carried: judged.audience.route.clone().map(|route| Carried {
                            route,
                            rows: view.shown().iter().map(CarriedRow::from_shown).collect(),
                        }),
                        told: judged.verb.on_outcome.clone().map(|entry| {
                            crate::effect::rows::ToldTo {
                                pack: judged.owner.clone(),
                                entry,
                            }
                        }),
                        judged_for: Some(judged.input.recipients.clone()),
                        reads_recipients: judged.verb.reads_recipients,
                        pack: Some(judged.owner.clone()),
                        called_by: f.from_outer.by_pack.clone().filter(|pack| {
                            judged.owner == core_pack::CORE && *pack != core_pack::CORE
                        }),
                        read: view
                            .served()
                            .into_iter()
                            .map(|s| (s.key, s.version))
                            .chain(inside)
                            .chain(above.iter().cloned())
                            .collect(),
                        paid_charge: None,
                    }
                });
                if named && let Some(send) = &mut awaited {
                    send.proof = Some(waiting::SendProof::of(
                        InnerRead::joined(view.sources(), &inside),
                        read_bytes,
                    ));
                }
                record_view_read_inside_from_view(gate, f, &view, &inside, read_bytes);
                return Ok(Ran::WaitsOn(held, random, awaited, program_answer));
            }
            let held_from_helper =
                view.held_from_helper() || inside.iter().any(|inner| inner.held_from_helper);
            let read_inside = inside
                .iter()
                .flat_map(|inner| inner.served.iter().cloned())
                .collect();
            Ok(Ran::Answered(BodyOut {
                output: answer.output,
                exact_grants,
                batch: answer.batch,
                acts: Vec::new(),
                outside,
                bound,
                gate_ops: Vec::new(),
                shown: view.shown(),
                sources: InnerRead::joined(view.sources(), &inside),
                served: view.served(),
                weighed: view.weighed(),
                read_inside,
                asked: answer.asked,
                after: hands::After::Nothing,
                staged,
                read_bytes,
                arms: answer.arms,
                work: answer.work,
                work_about: answer.work_about,
                logged_from: answer.logged_from,
                next: answer.next,
                made: view.made_by_memory(),
                ends_in: answer.ends_in,
                named: made_with::Named {
                    model: answer.served_by_model,
                    kit: answer.handed_kit,
                },
                paid: paid::Paid {
                    read: paid_read,
                    cost: answer.cost,
                },
                floor,
                held_from_helper,
                run_facts,
                searched: view.was_searched(),
                partial: view.reads_were_cut(),
            }))
        }
    }
}

/// Live narrowed view of a verified same-pack `WaitingAct`, excluding the inner pack holder added
/// for the nested call so the inner verb can test Memory record readability as the outer verb sees
/// it without widening its own view.
fn waiting_outer_view(
    read: &ReadState,
    judged: &Judged,
    waiting: &WaitingAct,
    active_cut: Option<&run_cut::ActiveCut>,
) -> Option<crate::view::NarrowedView> {
    let waiting_actor = waiting.actor.thaw();
    let mut holders = match &waiting_actor {
        judge::ProvedActor::Carried { chain, .. } => chain.clone(),
        other => vec![other.holder()],
    };
    if let Some(who) = waiting.for_whom
        && !holders.contains(&who)
    {
        holders.push(who);
    }
    let mut readers = Vec::with_capacity(holders.len());
    for holder in &holders {
        let idx = judged.power.holders.iter().position(|h| h == holder)?;
        readers.push(judged.readers.get(idx)?.clone());
    }
    let mut iter = readers.into_iter();
    let caller = iter.next()?;
    let others: Vec<_> = iter.collect();
    let judges: Vec<bool> = holders
        .iter()
        .map(|h| h.kind != core_decls::grant::HolderKind::Pack)
        .collect();
    let packs: Vec<bool> = holders
        .iter()
        .map(|h| h.kind == core_decls::grant::HolderKind::Pack)
        .collect();
    let view = crate::view::NarrowedView::new(
        read,
        crate::view::BodyOf::Pack(judged.owner.clone()),
        caller,
        others,
    )
    .judging_writes_by(&judges)
    .with_packs_on_the_way(&packs)
    .kept_rows_from(waiting.at);
    Some(run_cut::apply_sight(view, active_cut))
}

/// Roster questions use the pack's own standing `people.read` Grant, never `memory.read` or the caller's.
fn pack_holds_people_read(read: &ReadState, judged: &Judged) -> bool {
    let Some(row) = read.verbs.get(&crate::core_body::part_b::people::READ) else {
        return false;
    };
    judge::judge_power_under(
        read,
        &row.entry.decl,
        &crate::core_body::part_b::people::READ,
        core_decls::grant::Reach::At(judged.input.place),
        &ProvedActor::Pack(judged.owner.clone()),
        None,
        &judged.input.place,
    )
    .is_ok()
}

/// Admit the file before serving it. From that point on even a negative status (archived,
/// missing bytes) depends on the rows served. Record them before inspecting the version.
fn readable_artifact_file_for_pack(
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    active_cut: Option<&run_cut::ActiveCut>,
    view: &crate::view::NarrowedView,
    file: Id,
    version: u64,
) -> Option<Place> {
    if version == 0 {
        return None;
    }
    let file_key = RowKey::by_id(core_rows::memory::TABLE_ENTITY, file);
    read.tables.file_kinds.values().find_map(|(pack, kept)| {
        let file_row = view.get_as_pack_if(pack, &file_key, |row| {
            row.kind == kept.kind
                && may_read_file_for(read, judged, f, active_cut, &kept.read_verb, row.place)
        })?;
        let version_kind = read.tables.kinds.get(&kept.version_kind)?;
        let version_key =
            core_pack_api::file_version_key(version_kind.table.clone(), file, version);
        let version_row =
            view.get_as_pack_if(pack, &version_key, |row| row.kind == kept.version_kind)?;
        crate::core_body::part_b::people::file_version_stands(
            kept,
            &version_key,
            &version_row,
            version,
            &|k| view.whole().blobs_of_row(k),
        )
        .then_some(file_row.place)
    })
}

/// The rows of each active pack that declares `Declaration::file_kinds`, as that pack's own body
/// would be shown them for this act's exact readers, plus any active run cut: what a picture face
/// is read through.
fn file_packs_shown(
    read: &ReadState,
    judged: &Judged,
    active_cut: Option<&run_cut::ActiveCut>,
) -> crate::core_body::part_b::people::FilePacks {
    let mut out = crate::core_body::part_b::people::FilePacks::new();
    for (pack, kept) in read.tables.file_kinds.values() {
        if read.verbs.get(&kept.read_verb).is_none() || out.contains_key(pack) {
            continue;
        }
        let rows = judged.pack_view(read, pack.clone());
        out.insert(pack.clone(), run_cut::apply_sight(rows, active_cut));
    }
    out
}

/// One rule for the read of a pack that keeps files (`FileKindDecl::read_verb`) on every
/// picture-face read/write and pack file check: the judge's own `judge::judge_power` at the file's
/// place (enforcing verb in force, standing machines, role table, Card T13 `packs_grants_count`,
/// and S19 pause), plus any active run cut.
fn may_read_file_for(
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    active_cut: Option<&run_cut::ActiveCut>,
    read_verb: &Name,
    place: core_rows::scope::Place,
) -> bool {
    let Some(row) = read.verbs.get(read_verb) else {
        return false;
    };
    // Core face operations act for the original holders. A pack helper, like a nested call,
    // must additionally meet this pack's own Grant, including its active catalogue hash.
    let carried;
    let actor = if judged.owner == core_pack::CORE {
        &judged.actor
    } else {
        if matches!(judged.actor, ProvedActor::Invitee { .. }) {
            return false;
        }
        let pack = judge::pack_holder(&judged.owner);
        let mut chain = judged.power.holders.clone();
        if !chain.contains(&pack) {
            chain.push(pack);
        }
        let proof = judged.actor.carries();
        carried = ProvedActor::Carried {
            outer: f.call,
            first: judged.actor.holder(),
            chain,
            owner_grade: proof.owner_grade,
            sign_in_alone: proof.sign_in_alone,
        };
        &carried
    };
    let Ok(power) = judge::judge_power(read, &row.entry.decl, actor, Some(judged.for_whom), &place)
    else {
        return false;
    };
    active_cut
        .is_none_or(|active| run_cut::allows_power_at(read, active, f, judged, row, &power, place))
}

/// The read state a body runs on, and the step profile's handle of the host's call when this act is that call (never an
/// inner act's): the body's snapshot copies carry it, so a raw read in the body's span is timed.
#[inline(never)]
fn read_for_body(gate: &Gate, f: &Flight, times: Times) -> (Box<ReadState>, Option<StepHandle>) {
    let mut read = Box::new(gate.read_state(times));
    let steps = gate.steps_of(&f.call);
    if let Some(steps) = &steps {
        read.snapshot.carry_steps(steps.clone());
    }
    (read, steps)
}

/// A pack's body, or a step of the Gate's in the place of a core verb's, run inside the step profile's span of it: the
/// span opens for an actor the Gate proved to be the Owner (`owner`, asked only under a profile), and the body's return
/// begins the commit's preparation. For anyone else the call's chain breaks off here and leaves no record.
fn body_span<T>(
    steps: Option<&StepHandle>,
    owner: impl FnOnce() -> bool,
    body: impl FnOnce() -> T,
) -> T {
    Step::PackBody.begins(steps.filter(|_| owner()));
    let answer = body();
    Step::CommitPrepare.begins(steps);
    answer
}

/// The rows the judgement read, pinned as expectations of the write (GA-2, the part the Store
/// can check under its lock): the rows of the Grants the act runs under and the role table's rows.
fn pins(read: &ReadState, allowed: &Allowed) -> Batch {
    let mut batch = Batch::new();
    for grant in allowed.under.iter().filter_map(|u| u.basis.grant()) {
        let key = RowKey::by_id(core_grant::rows::TABLE_GRANT, grant.0);
        if let Some(row) = read.snapshot.get(&key) {
            batch = batch.expect(key, Expected::Version(row.version()));
        }
    }
    let role = core_grant::KEY_ROLE_TABLE;
    for key in [
        core_setting::default_row_key(&role),
        core_setting::value_row_key(&role, &SettingPlace::Vault),
    ] {
        let is = read
            .snapshot
            .get(&key)
            .map_or(Expected::Absent, |row| Expected::Version(row.version()));
        batch = batch.expect(key, is);
    }
    batch
}

/// GR11, the replay window: a caller's proof by a key names a nonce (the challenge's, which is the
/// call's id), and Grant's planner spends it once, bound to the request and to this machine, with a
/// row expected absent. The Gate joins that row to the act's batch, so the spend and the effect land
/// in the one admitting commit or not at all; a proof whose nonce was spent is refused with Grant's
/// word. A sign-in, the one machine, a pack's own Grant and a body's call of another verb present
/// no proof with a nonce. An act held and then dropped spent nothing and may be called again.
// TRIAL[join-GR11-read]: a read writes no row of its own and may be asked again under the same id (gate-j7a-1), so its proof's nonce is not spent; the design's replay window names requests with an effect.
fn spent_proof(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    place: Place,
) -> Result<Batch, Refusal> {
    let (ProvedActor::Person(proved) | ProvedActor::Invitee { proved, .. }) = &f.actor else {
        return Ok(Batch::new());
    };
    let core_people::ProofKind::Key { key, .. } = proved.kind else {
        return Ok(Batch::new());
    };
    if !judged.verb.is_write() {
        return Ok(Batch::new());
    }
    let spent = core_grant::replay::SpentNonce {
        proof: key.id(),
        nonce: f.call.0,
        request: f.request,
        machine: gate.machine,
    };
    core_grant::replay::spend_nonce(&read.snapshot, &spent, place)
}

/// Where a step of a try lands: what the body's view served goes to Run's record of the try
/// (`core_run::record_served`), in the step's own commit. Only an act that is a due job's firing
/// (`Origin::Job`) whose work has an open try here is a step of a try; a host's call is a step of
/// none. The tick drops the rows after the try's close (`tick::due::drop_served_of`).
// A refusal of Run (a fence that no longer stands, a closed try: RN-3, such a try may write nothing) refuses
// the act's commit: the act does not land beside a try it no longer runs under.
fn served_to_the_try(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    served: &[crate::types::ServedRow],
    times: Times,
) -> Result<Batch, Refusal> {
    let Origin::Job { work, .. } = &f.origin else {
        return Ok(Batch::new());
    };
    // Run checks the try and its fence whatever the step read: a step that read nothing lands beside no closed try either.
    let view = &read.snapshot;
    let open = core_run::open_try_of(view, core_run::WorkId(*work));
    let Some(tr) = open else {
        return Ok(Batch::new());
    };
    let here = core_run::Here {
        machine: MachineId(gate.machine),
        copy: gate.copy,
        now: times.authority,
    };
    let rows: Vec<core_run::Served> = served
        .iter()
        .map(|s| core_run::Served {
            key: s.key.clone(),
            version: s.version,
            place: s.place,
            part: s.part,
        })
        .collect();
    core_run::record_served(view, &here, tr.reference(), &rows)
}

/// The one row a read that is recorded leaves (`VerbDecl::logged_in`): made here from the proved act and the
/// caller's own arguments, never from anything the body answered, so it cannot hold the answer. Keyed by the act's
/// id, in the kind its pack declared, at the act's place. Empty for every other verb.
fn logged_read(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    served: &[crate::types::ServedRow],
    logged_from: &[RowKey],
    times: Times,
) -> Result<Batch, Refusal> {
    let Some(kind) = judged
        .verb
        .logged_in
        .as_ref()
        .filter(|_| !judged.verb.is_write())
    else {
        if !logged_from.is_empty() {
            return Err(Refusal::new(
                crate::words::READ_WROTE,
                format!(
                    "the verb {} named logged_from without declaring logged_in",
                    judged.verb.name
                ),
            ));
        }
        return Ok(Batch::new());
    };
    let kind_decl = read.tables.kinds.get(kind).ok_or_else(|| {
        Refusal::new(
            commit::words::KIND_NOT_DECLARED,
            format!("no declaration in force declares the kind {kind}"),
        )
    })?;
    let table = kind_decl.table.clone();
    if kind_decl.readers == core_rows::store::ReaderRule::ReadersOfSources && logged_from.is_empty()
    {
        return Err(Refusal::new(
            core_memory::words::NO_SOURCE_NAMED,
            format!("a logged read of {kind} is read by the readers of its sources and names none"),
        ));
    }
    let row_key = RowKey::by_id(table, f.call.0);
    let mut log_place = judged.input.place;
    let mut log_readers: Option<core_rows::readers::Readers> = None;
    let mut lineage_batch = Batch::new();
    if !logged_from.is_empty() {
        for src in logged_from {
            if !core_memory::shapes::is_content_table(&src.table) {
                return Err(Refusal::new(
                    core_memory::words::SOURCE_NOT_MEMORY,
                    format!(
                        "a logged read source in {} is not a row of Memory",
                        src.table
                    ),
                ));
            }
            if !served.iter().any(|s| s.key == *src) {
                return Err(Refusal::new(
                    core_memory::words::NOT_SHOWN,
                    "a logged read names a source the act was not shown".to_string(),
                ));
            }
            if let Some(src_row) = read.snapshot.get(src) {
                log_readers = core_rows::readers::Readers::meet_fields(
                    log_readers.as_ref(),
                    src_row.readers.as_ref(),
                );
            }
        }
        if logged_from.len() == 1
            && let Some(src_row) = read.snapshot.get(&logged_from[0])
            && src_row.place.is_inside(&judged.input.place)
        {
            log_place = src_row.place;
        }
        let lineage = core_memory::lineage_for(&read.snapshot, logged_from)?;
        let mut lineage_draft = core_memory::lineage_draft(&row_key, log_place, &lineage);
        lineage_draft.readers = log_readers.clone();
        lineage_batch = Batch::new().put(lineage_draft);
    }
    let row = core_pack_api::ReadLogged {
        verb: judged.verb.name.clone(),
        actor: judged.actor.holder(),
        for_whom: judged.for_whom,
        at: times.recording,
        asked: judged.input.args.clone(),
    };
    let mut draft = core_rows::store::Draft::in_form(row_key, kind.clone(), log_place, &row)
        .map_err(|_| {
            Refusal::new(
                commit::words::KIND_NOT_DECLARED,
                format!("a row of the kind {kind} has no stored form"),
            )
        })?;
    if !logged_from.is_empty() {
        draft.readers = log_readers;
    }
    Ok(Batch::new().put(draft).and(lineage_batch))
}

// The catalogue is the authority, not the pack linked into the host. Keep only the
// verified declaration's receipt words, scoped to the snapshot's catalogue mark.
struct ReceiptWords(Vec<Name>);

fn declares_receipt_word(
    view: &core_store::Snapshot,
    owner: &Name,
    word: &Name,
) -> Result<bool, Refusal> {
    let key = format!("gate.receipt_words/{owner}");
    if let Some(words) = view
        .kept(key.as_bytes())
        .and_then(|v| v.downcast::<ReceiptWords>().ok())
    {
        return Ok(words.0.contains(word));
    }
    let Some(declared) = core_pack::read_row(view, owner)?
        .and_then(|(_, row)| row.declaration(&row.pin_in_force()?.hash).ok())
    else {
        return Ok(false);
    };
    let words = ReceiptWords(declared.words.receipt_words);
    let found = words.0.contains(word);
    let tables = BTreeSet::from([core_pack::TABLE_CATALOGUE]);
    view.keep(key.as_bytes(), &tables, std::sync::Arc::new(words));
    Ok(found)
}

/// The word a done act's receipt ends in (`Answer::ends_in`): one of the receipt words the declaration in force of
/// the body's OWN pack lists (`words.receipt_words`), read from the pack's catalogue row. A word of another pack,
/// of the core, an error word and a word nobody declared refuse the whole act; a body that names none leaves the
/// receipt without a word, as before.
fn receipt_word(
    snapshot: &core_store::Snapshot,
    judged: &Judged,
    ends_in: Option<Name>,
) -> Result<Option<Name>, Refusal> {
    let Some(word) = ends_in else { return Ok(None) };
    if declares_receipt_word(snapshot, &judged.owner, &word)? {
        return Ok(Some(word));
    }
    Err(Refusal::new(
        crate::words::RECEIPT_WORD_NOT_DECLARED,
        format!(
            "{} answered that its receipt ends in {word}, which the pack {} does not declare among its words.receipt_words",
            judged.verb.name, judged.owner
        ),
    ))
}

/// Need SKILL-N4: the one pattern of Secret's scan that the risky Setting `secret.scan_allows_pattern`, in force at
/// the vault, lets through; none by default.
pub(crate) fn pattern_scan_allows(read: &ReadState) -> Option<Name> {
    core_secret::scan::allowed_pattern_in_force(
        crate::tables::value_at_vault(
            &read.snapshot,
            &read.tables.keys,
            &core_secret::scan::KEY_SCAN_ALLOWS_PATTERN,
        )
        .as_ref(),
    )
}

/// Need SKILL-N4: an act's input that a pack wrote (`Flight::input_by_a_pack`) is scanned as a put's body is, its
/// framing read by nothing, before a held or a waiting row keeps it; a caller's own input is no pack's put.
pub(super) fn refused_for_a_packs_input(read: &ReadState, f: &Flight) -> Option<Refusal> {
    let pattern = f
        .input_by_a_pack()
        .then(|| {
            core_secret::scan::first_pattern_in_stored(&f.input, pattern_scan_allows(read).as_ref())
        })
        .flatten()?;
    Some(core_secret::scan::refused_for_pattern(
        &pattern,
        "the input a pack wrote for the act",
    ))
}

/// Need SKILL-N4: the first pattern of Secret's scan, other than `allowed`, in what a pack's act puts: each row's key,
/// and its body read field by field as stored (`first_pattern_in_stored`: the framing hides nothing), the staged
/// bytes a row of the batch uses, the key and bytes of each piece of work it enqueues and what a try leaves for the
/// next (Run keeps them in rows), and the answer the act keeps or hands to the act that waits; each read as a stored
/// body is. It answers a pattern's name and which put held it (a row's table and place in the batch, a blob's hash).
fn first_secret_pattern_of_put(
    allowed: Option<&Name>,
    batch: &Batch,
    used: &[(core_rows::store::BlobHash, nested::StagedPart)],
    work: &[core_pack_api::EnqueueWork],
    outside: &[crate::effect::OutsideRequest],
    left: Option<&[u8]>,
    kept_answer: Option<&[u8]>,
) -> Option<(Name, String)> {
    let first = |content: &[u8], put: &dyn Fn() -> String| {
        core_secret::scan::first_pattern_in_stored(content, allowed).map(|pattern| (pattern, put()))
    };
    let rows = batch
        .wants
        .iter()
        .enumerate()
        .filter_map(|(n, want)| match want {
            core_rows::store::Want::Put(d) => first(&d.key.key, &|| {
                format!("the key of row {n} of the batch, in {}", d.key.table)
            })
            .or_else(|| {
                first(&d.body, &|| {
                    format!("the body of row {n} of the batch, in {}", d.key.table)
                })
            }),
            _ => None,
        });
    let blobs = used.iter().filter_map(|(hash, part)| {
        part.pattern_other_than(allowed)
            .map(|pattern| (pattern, format!("the staged bytes {}", hash.to_hex())))
    });
    let work = work.iter().enumerate().filter_map(|(n, w)| {
        first(&w.key, &|| format!("the key of work {n}, of {}", w.kind)).or_else(|| {
            first(&w.bytes, &|| {
                format!("the bytes of work {n}, of {}", w.kind)
            })
        })
    });
    let mut outside = outside.iter().enumerate().filter_map(|(n, req)| {
        first(&req.request, &|| {
            format!("the bytes of outside request {n} on port {}", req.port)
        })
    });
    let left = left.and_then(|left| first(left, &|| "what the try leaves for its next try".into()));
    let kept = kept_answer.and_then(|answer| {
        first(answer, &|| {
            "the answer the act keeps for a repeat of its call or hands on".into()
        })
    });
    let found = rows.chain(blobs).chain(work).chain(left).chain(kept).next();
    found.or_else(|| outside.next())
}

/// GA-2 still decides authority. Compare its ordered Grants, not the receipt's `under`,
/// which can also carry a separate Owner-access opening.
#[allow(clippy::too_many_arguments)]
fn grants_at_write(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    used_once: Option<core_checkin::AskId>,
    batch: &Batch,
    expected: Option<ExactGrants>,
) -> Result<(Allowed, Vec<Id>, Batch, Option<Batch>), Refusal> {
    let checked = room_seat::judge_again_for_commit(gate, read, f, judged, used_once, batch)?;
    // A nested call can change the selected name or the caller's sight before this
    // batch lands. Rebuild both from the commit snapshot without asking again.
    if judged.asks_fork_choice() {
        let fresh = judge_flight(gate, read, f, false)?;
        let key = &core_setting::KEY_FORK_TEMPLATE;
        if fresh.settings.get(key) != judged.settings.get(key) {
            return Err(Refusal::new(
                crate::words::STALE,
                "the fork choice changed before dispatch could commit",
            ));
        }
    }
    if let Some(exact) = expected {
        let held = f.resumed.as_ref().map(|(act, _)| act.under.as_slice());
        let grants = checked.0.under.iter().filter_map(|u| u.basis.grant());
        exact
            .at_write(held, grants.map(|g| g.0))
            .inspect_err(|_| f.from_outer.grant_mismatch.set(true))?;
    }
    Ok(checked)
}

/// Only core verbs currently have a grantless basis. Let a probe check such a
/// judgement through GateCalls, but never commit a pack's answer on core authority.
#[cfg(feature = "opened_for_its_tests")]
#[doc(hidden)]
pub fn probe_grants(
    gate: &mut Gate,
    req: CallReq,
    times: Times,
    probe: std::sync::Arc<dyn core_pack_api::CompiledBody + Send + Sync>,
) -> Result<Vec<Id>, Refusal> {
    let mut f = admit(gate, req, Origin::Host, FirstProof::default(), times).unwrap();
    let read = gate.read_state(times);
    let judged = judge_flight(gate, &read, &f, true)?;
    f.row.body = VerbBody::Pack(probe);
    let ran = run_body(gate, &f, &judged, times)?;
    let Ran::Answered(out) = ran else {
        panic!("the probe must answer locally");
    };
    let exact = out.exact_grants.expect("the probe must opt in");
    grants_at_write(
        gate,
        &gate.read_state(times),
        &f,
        &judged,
        None,
        &out.batch,
        Some(exact),
    )
    .map(|(_, under, _, _)| under)
}

/// Split an admitted local call at the same boundary as the Gate's GA-2 tests.
#[cfg(feature = "opened_for_its_tests")]
#[doc(hidden)]
pub fn call_across_change(
    gate: &mut Gate,
    req: CallReq,
    times: Times,
    before_body: impl FnOnce(&mut Judged),
    before_write: impl FnOnce(&mut Gate),
) -> CallAnswer {
    let f = admit(gate, req, Origin::Host, FirstProof::default(), times).unwrap();
    let mut judged = judge_flight(gate, &gate.read_state(times), &f, true).unwrap();
    assert!(matches!(judged.wait, Waits::Go(_)));
    before_body(&mut judged);
    let Ran::Answered(out) =
        room_seat::run_body_guarded(gate, &gate.read_state(times), &f, &judged, times).unwrap()
    else {
        panic!("expected a local batch");
    };
    before_write(gate);
    write(gate, &f, &judged, out, Vec::new(), times)
}

/// Parks one direct missing-power call through `held::power::hold_for_power` using the registered
/// target's exact power and risk cause (for `core-gate-tests` regression proofs).
#[cfg(feature = "opened_for_its_tests")]
#[doc(hidden)]
pub fn hold_call_for_power(
    gate: &mut Gate,
    req: CallReq,
    reason: Option<String>,
    times: Times,
) -> CallAnswer {
    let f = match admit(gate, req, Origin::Host, FirstProof::default(), times) {
        Ok(f) => f,
        Err(turned) => return turned.answer,
    };
    let read = gate.read_state(times);
    let ProvedActor::Person(proved) = &f.actor else {
        return refuse(
            gate,
            &f,
            None,
            Refusal::new(
                core_checkin::words::OTHER_ACT,
                "hold_call_for_power requires a proved person caller",
            ),
            Stage::Judging,
            times,
        );
    };
    let target = match held::target_power(&read, &f.row.entry.decl) {
        Ok(t) => t,
        Err(r) => return refuse(gate, &f, None, r, Stage::Judging, times),
    };
    let hold = held::PowerHold {
        requester: proved.person,
        power: target.power,
        cause: target.cause,
        legacy_key: target.legacy_key,
        effective_place: f.place,
        reach: core_gate_read::opening::normalize_reach(core_decls::grant::Reach::At(f.place)),
        reaches: f.row.entry.decl.effects.iter().cloned().collect(),
        reason,
        source: core_gate_read::opening::OpeningSource::Direct,
        program_meta: None,
        attached: true,
        independent_wait: false,
        wrap_opening_outcome: false,
        under: Vec::new(),
        seq: read.snapshot.seq(),
        plan_and_ladder: None,
        caller_view: None,
        callee_view: None,
        bound_selection: Vec::new(),
    };
    held::hold_for_power(gate, &read, &f, &hold, times)
}

/// After the body: the checks, the judgement again on the newest state, the plan, one commit.
fn write(
    gate: &mut Gate,
    f: &Flight,
    judged: &Judged,
    mut out: BodyOut,
    mut notes: Vec<HookNote>,
    times: Times,
) -> CallAnswer {
    let place = judged.input.place;
    // The check reads the store too (join C): the kind of a row that is already there, so that a
    // pack cannot archive another pack's record (TRIAL[gate-j7c-2]).
    let seen = gate.store.snapshot();
    // TRIAL[gate-g3-13]: the audience's rows are known only now; Scope's rule and the route are judged over what the view served.
    // SC26: bound over what the view proved; a served row or a source that cannot be found is shown to nobody, the Owner included.
    // Checked before post-body write/receipt-word checks so a body served disallowed plain rows cannot echo body-controlled
    // text (such as an undeclared `Answer::ends_in` in `receipt_word`) before audience binding runs.
    let disclosure_profile = crate::tables::disclosure_profile_in_force(&seen, &gate.tables.keys);
    if let Err(r) =
        judged
            .audience
            .bind_sources_with_profile(&out.sources, times.authority, disclosure_profile)
    {
        return refuse(gate, f, Some(judged), r, Stage::Body, times);
    }
    let seen_read = gate.read_state(times);
    let write_probe = body_write_batch(&out.batch, &out.bound, &out.gate_ops);
    let active_seen = match run_cut::check_body_writes(&seen_read, f, &write_probe) {
        Ok(active) => active,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Body, times),
    };
    // The place the power was judged at; for a pack's own job at the vault's level, judged for the whole vault, the places its act read.
    let read_at: Vec<Place> = std::iter::once(place)
        .chain(out.served.iter().map(|served| served.place))
        .collect();
    let within = match &judged.power.reach {
        core_grant::Reach::Vault => commit::Within::Read(&read_at),
        core_grant::Reach::At(judged_at) => commit::Within::Judged(judged_at),
    };
    if let Err(r) = commit::check_side_rows_over(
        &seen,
        within,
        &judged.owner,
        &judged.verb,
        &out.batch,
        &gate.tables,
        &|key| out.served.iter().any(|served| served.key == *key),
        &out.made,
        times.recording,
        &judged.readers,
        match &judged.actor {
            ProvedActor::Pack(pack) => *pack == judged.owner,
            ProvedActor::Carried { chain, .. } => {
                let own = core_decls::grant::pack_holder(&judged.owner);
                !chain.is_empty() && chain.iter().all(|h| *h == own)
            }
            _ => false,
        },
    ) {
        return refuse(gate, f, Some(judged), r, Stage::Body, times);
    }
    let kept_act = commit::KeptAct {
        place,
        destination: match judged.verb.shows_to {
            core_pack_api::ShownTo::Caller => None,
            core_pack_api::ShownTo::Input { .. } => {
                Some((&judged.audience.destination, &judged.audience.readers))
            }
        },
        people: Some(&seen_read.folded.people),
    };
    if let Err(r) = commit::check_kept_rows_over(
        &seen,
        &kept_act,
        &out.batch,
        &out.shown,
        &out.sources,
        &out.served
            .iter()
            .map(|s| &s.key)
            .chain(&out.read_inside)
            .collect::<Vec<_>>(),
    )
    .and_then(|()| hands::refuse_body_drafts_naming_readers(f, &seen, &out.batch))
    {
        return refuse(gate, f, Some(judged), r, Stage::Body, times);
    }
    // THE SERVED FLOOR (decisions D3, D4, D5): every put of the body's batch is written no wider than what the act was
    // served (its body's view, its inner acts, its hooks before the verb), as each value was at the serve.
    let floor =
        core_rows::readers::Readers::meet_fields(out.floor.as_ref(), f.hooks_floor.as_ref());
    let writer = judged.actor.holder().person_id();
    out.batch = match commit::with_served_floor(
        &seen,
        &gate.tables.kinds,
        std::mem::replace(&mut out.batch, Batch::new()),
        floor.as_ref(),
        writer,
    ) {
        Ok(batch) => batch,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Body, times),
    };
    // The Gate's own row, after the check of what the body wrote: a pack writes no row of Check-in's.
    out.batch = with_erase_entry(out.batch, judged, &seen);
    if !judged.verb.is_write() && !out.outside.is_empty() {
        let r = Refusal::new(
            crate::words::READ_WROTE,
            format!(
                "the read {} asked for a request that leaves the vault",
                judged.verb.name
            ),
        );
        return refuse(gate, f, Some(judged), r, Stage::Body, times);
    }
    if active_seen
        .as_ref()
        .is_some_and(|a| a.is_dispatch_seat_fill(f))
        && !out.outside.is_empty()
    {
        let r = Refusal::new(
            core_gate_read::carry::words::CARRY_ANSWER_NOT_KEPT,
            "a bound seat fill makes no outside requests",
        );
        return refuse(gate, f, Some(judged), r, Stage::Body, times);
    }
    // Needs SLATE-CR-3 and CLIP-N3: the word the body says its done act's receipt ends in is one its own pack declared.
    let ends_in = match receipt_word(&seen, judged, out.ends_in.take()) {
        Ok(word) => word,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Body, times),
    };
    // Need G3: a use names bytes this very act staged. A hash alone binds nothing: a body that names the hash of
    // bytes another row keeps, which it never held, is refused, so no row of its own could open them to it.
    if let Some(u) = out.batch.uses.iter().find(|u| {
        !out.staged
            .get(&u.hash)
            .is_some_and(nested::StagedPart::on_disk)
    }) {
        let r = Refusal::new(
            words::LARGE_BYTES_USE_REFUSED,
            format!(
                "{} binds large bytes to a row of {} that its act did not stage",
                judged.verb.name, u.key.table
            ),
        );
        return refuse(gate, f, Some(judged), r, Stage::Body, times);
    }
    // The parts the batch uses, each once; what was staged and is not used is removed at the act's end (`go_on`).
    let used: Vec<(core_rows::store::BlobHash, nested::StagedPart)> = out
        .staged
        .into_iter()
        .filter(|(hash, _)| out.batch.uses.iter().any(|u| u.hash == *hash))
        .collect();
    // PK21: a hook after the verb refuses nothing and changes nothing of the result.
    let forwarded = matches!(
        f.origin,
        Origin::Nested {
            carried: Some(_),
            ..
        }
    );
    let mut hooks_after_floor = None;
    let (mut output, hook_work, hook_proposals) = hooks::after(
        gate,
        judged,
        &f.input,
        out.output,
        forwarded,
        active_seen.as_ref(),
        &mut notes,
        &mut hooks_after_floor,
    );
    let floor =
        core_rows::readers::Readers::meet_fields(floor.as_ref(), hooks_after_floor.as_ref());
    // Card T13: what the hooks added is kept on the act's measurement row, beside its receipt (`measurement`).
    // TRIAL[gate-g6-7]: a refusal at the write keeps the notes of the hooks before the verb only, and an act held for an ask keeps none.

    // GA-2: a NEW read state, judged again; nothing can land between it and the commit, because
    // every entry holds `&mut Gate` and the commit door is the one writer.
    let read = gate.read_state(times);
    let opening_resume_meta = f
        .resumed
        .as_ref()
        .and_then(|(held, _)| opening::resume::attached_opening_outcome_meta(&read, held));
    let program_opening_meta = f
        .resumed
        .as_ref()
        .and_then(|(held, _)| opening::resume::program_opening_meta(&read, held));
    let direct_once_power = f
        .resumed
        .as_ref()
        .is_some_and(|(held, _)| held::power::is_direct_once_power_resume(&read, held));
    let is_once_opening = opening_resume_meta.is_some_and(|(_, is_once)| is_once)
        || program_opening_meta.is_some()
        || direct_once_power;
    let used_once = is_once_opening.then(|| f.resumed.as_ref().expect("resumed").0.ask);
    let (allowed, under, owner_pins, once_spend) = match grants_at_write(
        gate,
        &read,
        f,
        judged,
        used_once,
        &out.batch,
        out.exact_grants,
    ) {
        Ok(checked) => checked,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Write, times),
    };
    let pre_write_probe = body_write_batch(&out.batch, &out.bound, &out.gate_ops);
    let active_pre = match run_cut::check_pre_commit_cut(
        &read,
        f,
        judged,
        &allowed,
        &pre_write_probe,
        &output,
    ) {
        Ok(active) => active,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Write, times),
    };
    let allowed_pattern = pattern_scan_allows(&read);
    // THE SERVED FLOOR, until run 3 stamps the carriers of words between acts (decision D6): an act served a held row
    // carries nothing of it into a later act. Each carrier refuses by the one word, naming the carrier alone.
    if floor.is_some() {
        let carrier = [
            // An empty answer holds no word of a row: an act that answers nothing hands nothing.
            (
                judged.verb.answer_not_kept
                    && !output.is_empty()
                    && f.answer_waited_on(&read.snapshot),
                "hand its answer to an act that waits on it",
            ),
            (
                !out.work.is_empty() || !hook_work.is_empty(),
                "enqueue work",
            ),
            (
                matches!(out.next, core_pack_api::NextMove::TryAgainAfter { .. }),
                "leave words for its next try",
            ),
            (!notes.is_empty(), "let a hook write a note"),
            // The audience rule judges a request's sources by the walk alone (`bind_sources`): no field reaches it yet.
            (!out.outside.is_empty(), "send a request outside the vault"),
        ]
        .into_iter()
        .find_map(|(carries, what)| carries.then_some(what));
        if let Some(what) = carrier {
            return refuse(
                gate,
                f,
                Some(judged),
                commit::held_floor_not_carried(what),
                Stage::Body,
                times,
            );
        }
    }
    // Need N4: a model or a kit is named only by a verb whose declaration says so, a model only at the model slot,
    // and a model's name is within the bound of a name and holds no secret.
    let named = match made_with::checked(
        &judged.verb,
        made_with::at_the_model_slot(gate, &judged.owner, &f.origin),
        std::mem::take(&mut out.named),
        allowed_pattern.as_ref(),
    ) {
        Ok(named) => named,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Body, times),
    };
    // Need G21: a cost is stated only by an act that paid something.
    if let Err(r) = out.paid.checked(&judged.verb.name, f.hold) {
        return refuse(gate, f, Some(judged), r, Stage::Body, times);
    }

    let grants_used = last_uses(&read, &under, times);
    // Need G81: the due rows the body arms and disarms, judged on this same state and written with its batch.
    // What is armed about a row this commit takes away is disarmed by the commit door (`arming::disarmed_with`).
    // Need CHID-N3: the job and row whose firing in flight this act is, so that its own arming of its moment fires once more.
    let firing = match &f.origin {
        Origin::Job { job, .. } => core_pack_api::armed_about(&f.input)
            .ok()
            .map(|about| (job, about)),
        _ => None,
    };
    let firing = firing.as_ref().map(|(job, about)| (*job, about));
    if active_pre
        .as_ref()
        .is_some_and(|a| a.is_dispatch_seat_fill(f))
        && !out.arms.is_empty()
    {
        let r = Refusal::new(
            core_gate_read::carry::words::CARRY_ANSWER_NOT_KEPT,
            "a bound seat fill arms or disarms no jobs",
        );
        return refuse(gate, f, Some(judged), r, Stage::Body, times);
    }
    let firing_program_owned = armers_program_of(&read, f);
    let firing_program = firing_program_owned
        .as_ref()
        .map(|ap| (&ap.job, ap.armer, &ap.program));
    let arm_view = run_cut::apply_sight(judged.view(&read), active_pre.as_ref());
    let armed = match arming::batch_of(
        gate,
        &arm_view,
        &judged.input.place,
        &judged.owner,
        &judged.verb,
        &judged.actor,
        &judged.power.holders,
        judged.for_whom,
        &out.batch,
        &out.arms,
        firing,
        firing_program,
        times.recording,
        active_pre.is_some(),
    ) {
        Ok(batch) => batch,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Body, times),
    };
    // Need G4: the work the body enqueues, and for a try's entry the end of its try, both in this act's commit.
    let armed = match work::batch_of(
        gate,
        &read,
        f,
        judged,
        &output,
        &out.work,
        &out.work_about,
        &out.next,
        &under,
        active_pre.as_ref(),
        times,
        &mut notes,
    )
    .map(|batch| armed.and(batch))
    {
        Ok(batch) => batch,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Body, times),
    };
    // Needs G177 and BUDGET-N2: the calls the hooks after the verb enqueued, as work of their own packs, in this act's commit.
    let source = work::HookSource {
        place: judged.input.place,
        actor: f.actor.holder(),
        act: f.call.0,
    };
    let armed = armed
        .and(work::batch_of_hooks_in_cut(
            gate,
            &read,
            source,
            &hook_work,
            allowed_pattern.as_ref(),
            active_pre.as_ref(),
            times,
            &mut notes,
        ))
        .and(run_cut::delete_pending_if_resumed(&read.snapshot, f));
    let hook_proposed = if hook_proposals.is_empty() {
        Batch::new()
    } else {
        let body_served: Vec<RowKey> = out
            .served
            .iter()
            .map(|s| s.key.clone())
            .chain(out.read_inside.iter().cloned())
            .collect();
        let proposal_cx = hooks::ProposalContext {
            read: &read,
            flight: f,
            judged,
            body_batch: &out.batch,
            body_shown: &out.shown,
            body_sources: &out.sources,
            body_served: &body_served,
            floor: floor.as_ref(),
            allowed_pattern: allowed_pattern.as_ref(),
            active_cut: active_pre.as_ref(),
            times,
        };
        hooks::compose_proposals(&proposal_cx, hook_proposals, &mut notes)
    };
    let served = match served_to_the_try(gate, &read, f, &out.served, times) {
        Ok(batch) => batch,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Write, times),
    };
    // Need N4: what made the act's words, for its receipt, and the try's row that keeps it for the acts after this one.
    let (made_with, served) = match made_with::of_act(gate, &read, f, named, times) {
        Ok((made_with, kept)) => (made_with, served.and(kept)),
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Write, times),
    };
    // GR11: the nonce of the caller's proof is spent in this, the admitting commit, in the act's own batch.
    let spent = match spent_proof(gate, &read, f, judged, place) {
        Ok(batch) => batch,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Write, times),
    };
    // A read applies nothing and keeps no answer; an archive or an image is not kept (C74).
    let read_only = matches!(judged.verb.access, core_pack_api::Access::Read);
    // A read that is recorded: the Gate's own row of who read and what was asked, in the pack's kind, in this commit.
    let armed = match logged_read(&read, f, judged, &out.served, &out.logged_from, times) {
        Ok(row) => armed.and(row),
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Write, times),
    };
    // Need G3: an act that read large bytes keeps no answer either. A kept answer is a stored row, and the erase of
    // the row the bytes went with frees their file and no kept answer.
    // Need G34, until the second run serves kept answers through the forward door after the session check
    // (DESIGN-READING line 9): a forward, and every act under one, keeps no answer.
    // Need WEB-N2: an act that made a paid read scrubs any secret-pattern span identically on its
    // first response and stored kept answer, then keeps its answer whatever its verb says (`Paid::keeps`).
    out.paid
        .scrub_for_storage(&mut output, allowed_pattern.as_ref());
    let keeps = !read_only && out.paid.keeps(&judged.verb, &output, allowed_pattern.as_ref(), gate) && !out.read_bytes && !matches!(out.after, hands::After::ForHost(_) | hands::After::OfferLeaves(_)) && !matches!(f.origin, Origin::Nested { carried: Some(_), .. })
        // The served floor, until run 3 stamps a kept answer (decision D6): an act served a held row lands and keeps no
        // answer, as an act that read large bytes keeps none; a repeat of its call is told the answer is not kept.
        && floor.is_none()
        // ApproveOnce is single-use: repeating its CallId returns the terminal end only.
        && !is_once_opening
        && f.from_outer.setting_proposal_commit.is_none();
    let direct_only_program = program_opening_meta.is_some_and(|meta| meta.direct_only);
    let hands_answer = !direct_only_program
        && (judged.verb.answer_not_kept
            || (program_opening_meta.is_some()
                && !read_only
                && !out.read_bytes
                && floor.is_none()));
    // Need SKILL-N4: a put a pack caused (the act's pack, or one that wrote its input) whose content holds a value of a
    // pattern of Secret's scan is refused, naming the pattern and the put, before any byte reaches the Store; the core's
    // own acts are not scanned. The answer is read when the act keeps it or an act waits on it (c-gate-18b's MED 3).
    let by_pack = judged.owner != core_pack::CORE || f.input_by_a_pack();
    let left = if let core_pack_api::NextMove::TryAgainAfter { left, .. } = &out.next {
        Some(left.as_slice())
    } else {
        None
    };
    if by_pack
        && let Some((pattern, put)) = first_secret_pattern_of_put(
            allowed_pattern.as_ref(),
            &out.batch,
            &used,
            &out.work,
            &out.outside,
            left,
            (keeps || (hands_answer && f.answer_waited_on(&read.snapshot)))
                .then_some(output.as_slice()),
        )
    {
        return refuse(
            gate,
            f,
            Some(judged),
            core_secret::scan::refused_for_pattern(&pattern, &put),
            Stage::Body,
            times,
        );
    }
    // Need G2: what the entry that hears writes itself to the kinds its pack hears, marked below once the commit's basis is known.
    let own_heard = f.heard.as_ref().map(|_| out.batch.clone());
    // Need G2: the rows an erase takes away take with them the told marks that no stretch of a hearing pack will clear.
    let erased = if [
        crate::core_body::part_a::memory::ERASE,
        crate::core_body::part_a::memory::ERASE_PICKED,
    ]
    .contains(&judged.verb.name)
    {
        heard::marks_going_with(&read.snapshot, &read.tables, &out.batch)
            .and(crate::tick::hear::untold_marks_of_an_erase(
                gate, &out.batch, times,
            ))
            .and(session_evidence::erased_bindings(
                &read.snapshot,
                &out.batch,
            ))
    } else {
        Batch::new()
    };
    // A body's plain delete TRAVELS (need ART-N5): Replica's delete mark is joined to the body's batch. The mark of a
    // plain row is ordered by stamps: the row is gone on every machine, and a row written again LATER under the same
    // key stands on every machine, because every commit is stamped past the mark, and past the row, that stand at a
    // key it puts under (`commit::land_with_outcomes`, `core_replica::stamp_from`). Refused here: a batch that changes
    // the content of a record joined by identity, or that puts a row under a key deleted for good. The view handed is
    // the Store's whole snapshot, never the act's narrowed view: a record or a mark that is held but not shown to this
    // act must read as held.
    let body = match core_replica::deletes_that_travel(
        &read.snapshot,
        &read.tables.kinds,
        out.batch,
        times.recording,
    ) {
        Ok(batch) => batch,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Body, times),
    };
    // The packs' needs SUM-HELD-UNKEPT, MR-6 and H2D: an answer its verb says is not kept is handed ONCE to the act
    // that waits on this one, on that act's row, with the rows this act read and the rows its request may have been
    // made from: by a resumed act (below) and by an act run again after it waited (`Flight::ends_the_wait`).
    let handed = hands_answer.then(|| {
        waiting::Handed::of(
            output.clone(),
            &f.origin,
            &read.snapshot,
            &out.served,
            &out.read_inside,
            &out.sources,
            out.read_bytes,
        )
    });
    let measured = measurement::row(
        f,
        place,
        &notes,
        allowed_pattern.as_ref(),
        &out.served,
        &out.read_inside,
        keeps,
    );
    let mut batch = body
        .and(hook_proposed)
        .and(grants_used)
        .and(erased)
        .and(armed)
        .and(out.bound)
        .and(spent)
        .and(pins(&read, &allowed))
        .and(owner_pins)
        .and(served)
        .and(f.ends_the_wait(&read.snapshot, None, handed.clone()))
        .and(measured);
    // c-gate-16b's MED 13: the seed an earlier refusal kept for this call is spent with the act that lands.
    batch = batch.and(seed_spent(&read.snapshot, &f.call));
    // Need WEB-N2: the act lands, so its own kept answer is what a repeat is given, and the first answer of its paid
    // read leaves the Gate's row of it.
    batch = batch.and(crate::effect::paid_read_landed(
        &read.snapshot,
        &f.call,
        &judged.verb.name,
        f.actor.holder(),
        judged.for_whom,
        place,
        Some(f.request),
    ));
    let by_standing = gate
        .quoted_call
        .as_ref()
        .is_some_and(|a| a.call == f.call && a.by_standing);
    if let Some((held, version)) = &f.resumed {
        let key = held_key(&held.id);
        let here = here(gate, times);
        // CHOICE[C28]: only the Gate spends a settled answer and keeps the held act.
        // CHOICE[C29]: for an effect that leaves the Store the answer is bound in the commit of the intent, and spent with the outcome.
        // GA-4, GA-9: the answer is spent in this commit, expecting the ask exactly as read; the
        // held row goes with it. Of two resumes, one lands. For an effect that leaves the Store,
        // `effect::journal_with` binds it (under `Origin::HeldResume`) and the outcome spends it.
        if by_standing {
            match core_checkin::close_covered_by_standing(
                &read.snapshot,
                held.ask,
                held.id.0,
                held.effect,
                &here,
            ) {
                Ok(b) => batch = batch.and(b),
                Err(r) => return refuse(gate, f, Some(judged), r, Stage::Write, times),
            }
        } else if out.outside.is_empty() {
            if let Some(spend_batch) = once_spend {
                batch = batch.and(spend_batch);
            } else {
                match core_checkin::spend(&read.snapshot, held.ask, held.id.0, held.effect, &here) {
                    Ok(b) => batch = batch.and(b),
                    Err(r) => return refuse(gate, f, Some(judged), r, Stage::Write, times),
                }
            }
        }
        batch = batch.and(opening::release_if_held(&read.snapshot, held));
        batch = batch.and(pack_batch_once::clear_record(&read.snapshot, &held.id));
        batch = batch.and(crate::meter::release_quote_hold(&read.snapshot, &held.id));
        if held::is_policy_hold(&read.snapshot, held) {
            batch = batch.and(held::clear_policy_hold(&read.snapshot, &held.id));
        }
        batch = batch.and(held::clear_hook_asks(&read.snapshot, &held.id));
        if let Some(boxed) = &f.from_outer.setting_proposal_commit {
            let (record, record_version) = &**boxed;
            match setting_proposal::commit_pins(&read, record, *record_version) {
                Ok(pins) => batch = batch.and(pins),
                Err(r) => return refuse(gate, f, Some(judged), r, Stage::Write, times),
            }
        }
        batch = waiting::inner_decided(
            &read.snapshot,
            &held.id,
            None,
            handed,
            batch
                .expect(key.clone(), Expected::Version(*version))
                .delete(key),
        );
    }
    // LN-3, GA-7: a paid act whose effect lands inside the Store is confirmed by this very commit,
    // so its hold is settled in it (Line: "settle in the commit of the outcome"); an effect that
    // leaves has its hold settled with the outcome the journal records. Need G21: at the cost the body stated.
    if out.outside.is_empty()
        && gate.metered.is_none()
        && let Some(hold) = &f.hold
    {
        let here = ThisMachine {
            machine: MachineId(gate.machine),
            machines: &read.folded.machine,
        };
        let unpaid_optional = judged
            .verb
            .money
            .as_ref()
            .is_some_and(|m| m.payer == core_pack_api::PayerLine::OfPlaceIfPresent)
            && !out.paid.read
            && out.paid.cost.is_none();
        let move_hold = if unpaid_optional {
            core_line::give_back(&read.snapshot, &here, hold, NotHappened::SurelyNotSent)
        } else {
            core_line::settle(&read.snapshot, &here, hold, out.paid.charge(&judged.money))
        };
        match move_hold {
            Ok(b) => batch = batch.and(b),
            Err(r) => return refuse(gate, f, Some(judged), r, Stage::Write, times),
        }
    }
    let mut header = f.header(place, under);
    let active_quote = gate
        .quoted_call
        .as_ref()
        .filter(|a| a.call == f.call)
        .cloned();
    let mut quoted_hold = None;
    let mut quoted_meter_batch = None;
    if let Some(active) = active_quote {
        match crate::meter::prepare_quoted_write(
            gate,
            &read,
            f,
            judged,
            &header,
            &active.quoted,
            out.outside.len(),
            active.by_standing,
            times,
        ) {
            Ok(Ok((meter_batch, meter_hold))) => {
                quoted_meter_batch = Some(meter_batch);
                quoted_hold = meter_hold;
            }
            Ok(Err((block_batch, refusal))) => {
                return refuse_with(
                    gate,
                    f,
                    Some(judged),
                    refusal,
                    Stage::Write,
                    times,
                    block_batch,
                );
            }
            Err(r) => return refuse(gate, f, Some(judged), r, Stage::Write, times),
        }
    }
    let (end, from, by, to) = if out.outside.is_empty() {
        if let Some(meter_batch) = quoted_meter_batch {
            batch = batch.and(meter_batch);
        }
        (
            ReceiptEnd::Applied,
            ActState::Go,
            ActMove::ApplyBatch,
            ActState::Applied,
        )
    } else {
        let mut hold = quoted_hold.or(f.hold);
        let mut nested_meter_batch = None;
        if quoted_hold.is_none()
            && let Some((meter_batch, meter_hold, beneficiary, extra_under)) =
                match crate::meter::meter_nested_fill(
                    gate,
                    &read,
                    f,
                    judged,
                    &header,
                    &out.outside,
                    times,
                ) {
                    Ok(found) => found,
                    Err(r) => return refuse(gate, f, Some(judged), r, Stage::Body, times),
                }
        {
            hold = Some(meter_hold);
            header.for_whom = beneficiary;
            for g in extra_under {
                if !header.under.contains(&g) {
                    header.under.push(g);
                }
            }
            nested_meter_batch = Some(meter_batch);
        }
        // The seam's header names where the act came from: a resumed act is journalled under
        // `Origin::HeldResume`, the one origin `journal_with` binds a held act's answer for.
        // TRIAL[gate-j1-2]: G6-call bound a resumed act's answer itself and froze the act's first origin, while G7-effect binds it only for `Origin::HeldResume`: both readings bind; the design (C29, step 3 1.17 "bind and journal") gives the bind to the journal step, so `call` hands that origin and binds nothing itself; a resumed nested act's intent then names no outer act.
        let journal_header = match &f.resumed {
            Some((held, _)) if !by_standing => ActHeader {
                origin: Origin::HeldResume(held.id),
                ..header.clone()
            },
            _ => header.clone(),
        };
        let carried = judged.audience.route.clone().map(|route| Carried {
            route,
            rows: out.shown.iter().map(CarriedRow::from_shown).collect(),
        });
        // Card T12: who hears the outcome is frozen here, at the bind.
        let told = judged
            .verb
            .on_outcome
            .clone()
            .map(|entry| crate::effect::rows::ToldTo {
                pack: judged.owner.clone(),
                entry,
            });
        // The rows the request may have been made from: the view's, the inner acts' (at the version this act's
        // snapshot holds), and the acts' further out.
        let above: &[(RowKey, Id)] = if let Origin::Nested { read, .. } = &f.origin {
            read
        } else {
            &[]
        };
        let inside = out.read_inside.iter().filter_map(|key| {
            read.snapshot
                .get(key)
                .map(|row| (key.clone(), row.version()))
        });
        let rows_read = out
            .served
            .iter()
            .map(|s| (s.key.clone(), s.version))
            .chain(inside)
            .chain(above.iter().cloned())
            .collect();
        let facts = JournalFacts {
            read: rows_read,
            carried,
            told,
            judged_for: Some(judged.input.recipients.clone()),
            reads_recipients: judged.verb.reads_recipients,
            pack: Some(judged.owner.clone()),
            called_by: f
                .from_outer
                .by_pack
                .clone()
                .filter(|pack| judged.owner == core_pack::CORE && *pack != core_pack::CORE),
            paid_charge: out
                .paid
                .read
                .then(|| out.paid.charge(&judged.money))
                .flatten(),
        };
        match crate::effect::journal_with(
            &read.snapshot,
            &journal_header,
            &out.outside,
            hold,
            &facts,
            times,
        ) {
            Ok(mut b) => {
                if crate::effect::is_proposal_batch(&b) {
                    if gate.metered.is_none()
                        && let Some(pre_hold) = f.hold
                        && !crate::effect::batch_touches_hold(&b, &pre_hold)
                    {
                        let here = ThisMachine {
                            machine: MachineId(gate.machine),
                            machines: &read.folded.machine,
                        };
                        b = b.and(crate::effect::settle_proposal_hold(
                            &read.snapshot,
                            &here,
                            &f.call,
                            &pre_hold,
                            facts.paid_charge,
                        ));
                    }
                    batch = batch.and(b);
                } else {
                    if let Some(meter_batch) = quoted_meter_batch {
                        batch = batch.and(meter_batch);
                    }
                    if let Some(meter_batch) = nested_meter_batch {
                        batch = batch.and(meter_batch);
                    }
                    batch = batch.and(b);
                }
            }
            Err(r) => return refuse(gate, f, Some(judged), r, Stage::Body, times),
        }
        (
            ReceiptEnd::IntentWritten,
            ActState::Go,
            ActMove::BindAndJournal,
            ActState::IntentWritten,
        )
    };
    if let Err(r) = GATE_LIFE.go(from, by, to) {
        return refuse(gate, f, Some(judged), r, Stage::Write, times);
    }
    // An archive or an image is not kept as the act's answer (C74: a repeat gives nothing); a
    // lend's or a reveal's kept answer is the body's own, without the bytes.
    // A read applies nothing, so it has no key of a call (GA-3 keeps the first answer of an act that
    // was applied; DESIGN.md 5 lists "a plain read" among the kinds that leave none): no row of
    // `gate.call` keeps what it showed, and a repeat reads again. A read resumed from "held" ends its
    // open key with no answer.
    // TRIAL[gate-j7a-1]: a kept read answer held an erased note's words (notes-23); built: a read keeps no answer and, unless it was held, writes no `gate.call` row; a plain read leaves no receipt either (`plain_read`).
    let output = match opening_resume_meta {
        Some((grant, _)) => postcard::to_allocvec(
            &crate::core_body::part_b::opening_request::OpeningOutcome::TargetDone {
                verb: judged.verb.name.clone(),
                output_form: judged.verb.output.clone(),
                output,
                grant,
            },
        )
        .expect("OpeningOutcome encodes"),
        None => output,
    };
    let keep_answer = keeps.then(|| output.clone());
    let after = out.after;
    // Need G2: the told marks of the stretch, the marks of the entry's own writes and the cursor's move, in this commit.
    let mut arrived = out.gate_ops;
    if let (Some(told), Some(own)) = (&f.heard, own_heard) {
        let basis = commit::basis_of_next(gate, &f.call, end);
        batch = batch.and(told.marks.clone()).and(heard::own_writes(
            &read.snapshot,
            &read.tables,
            &judged.owner,
            &own,
            &told.marks,
            basis,
        ));
        arrived.extend(told.acknowledge.clone());
    }
    let plan = CommitPlan {
        header,
        end,
        word: ends_in,
        batch,
        arrived,
        acts: out.acts,
        clear: f.clear.clone(),
        keep_answer,
    };
    // Need G3: the used parts lie in the Store's staging, sealed beside the rows, and the commit pins each to its
    // row as it lies: no part is read back or joined to another. A commit that does not land binds none; the act's
    // end removes them (`go_on`), and a stop before that leaves files no row uses, which the Store's next open removes.
    // A read that did not go on from a hold has no key of a call; a plain read leaves nothing (`plain_read`).
    let plain = plain_read::is_plain_read(f, judged, &plan, &after, !used.is_empty());
    let said = commit::Said {
        made_with,
        cost: out.paid.cost,
        partial: out.partial,
    };
    let outer_read = match &f.origin {
        Origin::Nested { read: above, .. } => above
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    *v,
                    read.snapshot.get(k).map_or(place, |r| r.place),
                )
            })
            .collect(),
        _ => Vec::new(),
    };
    let inner_read = out
        .read_inside
        .iter()
        .filter_map(|k| {
            read.snapshot
                .get(k)
                .map(|r| (k.clone(), r.version(), r.place))
        })
        .collect();
    let served_keys_for_versions: Vec<RowKey> = out
        .served
        .iter()
        .map(|s| s.key.clone())
        .chain(out.read_inside.iter().cloned())
        .collect();
    let measure_ctx = commit::run_measure::CallContext {
        request_digest: f.request,
        output_digest: Some(commit::run_measure::output_digest(&output)),
        is_read: read_only,
        is_plain_read: plain,
        is_money_hold: false,
        is_wait_call: false,
        has_prior_stage: f.hold.is_some() || f.resumed.is_some() || f.waited.is_some(),
        producer: commit::run_measure::compiled_producer_witness(
            gate,
            &judged.owner,
            &judged.verb.name,
        ),
        agent_id: active_pre
            .as_ref()
            .map(|a| a.record.agent)
            .or_else(|| run_cut::agent_run_of(&read, f, active_pre.as_ref()).map(|r| r.agent)),
        work_of_try: f
            .work_of_try()
            .or_else(|| active_pre.as_ref().map(|a| core_run::WorkId(a.record.work))),
        served: out
            .served
            .into_iter()
            .filter(|s| !commit::run_measure::is_transient_lifecycle_table(&s.key.table))
            .map(|s| (s.key, s.version, s.place))
            .collect(),
        inner_read,
        outer_read,
        run_facts: out.run_facts,
        held_id: f.resumed.as_ref().map(|(h, _)| h.id),
        ask_id: f.resumed.as_ref().map(|(h, _)| h.ask),
        outcome_of_call: outcome_of_call_arg(&f.origin, &judged.input.args),
    };
    let committed: Result<_, Refusal> = gate.publish_after(|gate| {
        let done = plain_read::commit_act(
            gate,
            plan.clone(),
            times,
            f,
            judged,
            said,
            plain,
            measure_ctx,
        )?;
        after_commit(gate, &done, times);
        Ok(done)
    });
    match committed {
        Ok(mut done) => {
            session_evidence::on_commit(gate, &f.call);
            if !served_keys_for_versions.is_empty() {
                let post_snap = gate.store.snapshot();
                let all_readers: Vec<crate::view::Reader> = judged
                    .readers
                    .iter()
                    .chain(&judged.audience.readers)
                    .cloned()
                    .collect();
                done.receipt.versions_beside = versions_beside_for_served(
                    &post_snap,
                    &gate.tables,
                    &all_readers,
                    judged,
                    &served_keys_for_versions,
                );
            }
            // SE-7, SE-1: a ticket is spent only now, against the proof of this commit.
            match hands::after_commit(gate, after, output, times) {
                Ok(output) => {
                    let output =
                        session_evidence::reconstruct_reply(gate, &read, f, judged, output);
                    CallAnswer::Done {
                        output,
                        receipt: done.receipt,
                    }
                }
                // The act stands; its bytes did not leave (an open lend ends at its cutoff).
                Err(refusal) => CallAnswer::Refused {
                    refusal,
                    receipt: Some(done.receipt),
                },
            }
        }
        Err(r) if r.word == crate::words::STALE => {
            let _ = session_evidence::on_rollback(gate, &f.call);
            stale(gate, f, &plan, r, times)
        }
        Err(r) => {
            let _ = session_evidence::on_rollback(gate, &f.call);
            refuse(gate, f, Some(judged), r, Stage::Write, times)
        }
    }
}

/// GA-6: the stale plan landed nothing; a second, small commit leaves the refusal's receipt. The
/// caller may call again (a refusal is not kept as the act's answer).
fn stale(
    gate: &mut Gate,
    f: &Flight,
    plan: &CommitPlan,
    refusal: Refusal,
    times: Times,
) -> CallAnswer {
    let refusal = Refusal::new(
        crate::words::STALE,
        format!(
            "the vault changed under the act; call it again ({})",
            refusal.why
        ),
    );
    let receipt = match commit::receipt_only(plan, crate::words::STALE) {
        Ok(mut only) => {
            only.batch = give_back(gate, f, times)
                .and(f.ends_the_wait(&gate.store.snapshot(), Some(&crate::words::STALE), None))
                .and(seed_kept(f, plan.header.place));
            only.clear = f.cleared_by_a_refusal();
            let stale_ctx = refusal_measure_ctx(gate, f, None, plan.header.place, times);
            match land_refusal(gate, f, only, stale_ctx, times) {
                Ok(receipt) => Some(receipt),
                Err(r) => return unstored(r),
            }
        }
        Err(_) => None,
    };
    CallAnswer::Refused { refusal, receipt }
}

/// c-gate-16b's MED 13: the row that keeps the seed of an act whose body ran, for a refusal's commit, keyed by the
/// call: run again under the same call id, the act draws the same bytes, so what its first run made from them (an
/// inner act that landed, a link's token) is made the same. Nothing when the body did not run or used no random
/// byte and called nothing. The row is the
/// Gate's own: no view of a body or a reader gives it.
/// An act a body called keeps none: its seed is made from the calling act's and its own call id (`random_seed`),
/// so the outer act's row stands for it.
fn seed_kept(f: &Flight, place: Place) -> Batch {
    if f.from_outer.random.is_some() {
        return Batch::new();
    }
    f.from_outer.drawn.get().map_or_else(Batch::new, |seed| {
        Batch::new().put(core_rows::store::Draft::of(
            RowKey::by_id(crate::kinds::TABLE_ACT_SEED, f.call.0),
            crate::kinds::KIND_ACT_SEED,
            place,
            &seed,
        ))
    })
}

/// The delete of the seed a refusal kept for `call` ([`seed_kept`]), on every path that ends its use: the act lands,
/// it is kept waiting (its waiting row keeps the seed from then on), or its held act is dropped.
pub(super) fn seed_spent(view: &dyn View, call: &CallId) -> Batch {
    let key = RowKey::by_id(crate::kinds::TABLE_ACT_SEED, call.0);
    view.get(&key).map_or_else(Batch::new, |row| {
        Batch::new()
            .expect(key.clone(), Expected::Version(row.version()))
            .delete(key)
    })
}

/// The seed a refusal kept for this call ([`seed_kept`]).
fn kept_seed(view: &dyn View, call: &CallId) -> Option<[u8; 32]> {
    view.get(&RowKey::by_id(crate::kinds::TABLE_ACT_SEED, call.0))?
        .read()
}

/// A refusal after the proof leaves a refusal's receipt (GA-1): a commit of the receipt alone (and
/// of the hold given back). It is not kept as the act's answer, but for a resumed act's end ([`end_awaited_inner`]).
fn refuse(
    gate: &mut Gate,
    f: &Flight,
    judged: Option<&Judged>,
    refusal: Refusal,
    stage: Stage,
    times: Times,
) -> CallAnswer {
    let (cleanup, retire_after) = session_evidence::on_rollback(gate, &f.call);
    let answer = refuse_with(gate, f, judged, refusal, stage, times, cleanup);
    if matches!(
        answer,
        CallAnswer::Refused {
            receipt: Some(_),
            ..
        }
    ) {
        session_evidence::retire_after_cleanup(gate, &retire_after);
    }
    answer
}

fn refuse_with(
    gate: &mut Gate,
    f: &Flight,
    judged: Option<&Judged>,
    refusal: Refusal,
    stage: Stage,
    times: Times,
    bookkeeping: Batch,
) -> CallAnswer {
    run_cut::spawn::clear_flight(f.call);
    // "Sign this first" is no end of the act: nothing is written, so the same call's id lands it when it is told
    // again with the device's signature. An act that held something by then (a wait, a hold of a line) ends here
    // as every refusal does, and its caller starts again under a new id. A held act resumed on its yes (q58) stays
    // held the same way, its yes not spent: its seat's next telling of the same call signs it and lands it once.
    if refusal.word == crate::words::SIGN_THIS_FIRST
        && gate.own_key.asked_in_this_run(f.call)
        && f.hold.is_none()
        && f.waited.is_none()
    {
        return unstored(refusal);
    }
    let moved = match stage {
        Stage::Judging if f.resumed.is_none() => {
            GATE_LIFE.go(ActState::Called, ActMove::ProveAndJudge, ActState::Refused)
        }
        // TRIAL[gate-g6-8]: step 3's table has no row from "go" to "refused" for a body that refuses or answers a batch that fails the checks; such a refusal is written with no move of the table.
        Stage::Judging | Stage::Body => Ok(ActState::Refused),
        // The power that ended between the call and the write (GA-2) is the vault changing under
        // the act, as a stale batch is: the rows "apply: stale" and "stale: refuse".
        Stage::Write => GATE_LIFE
            .go(ActState::Go, ActMove::ApplyBatch, ActState::Stale)
            .and_then(|_| GATE_LIFE.go(ActState::Stale, ActMove::RefuseStale, ActState::Refused)),
    };
    if let Err(r) = moved {
        return unstored(r);
    }
    let place = judged.map_or(f.place, |j| j.input.place);
    let under = judged
        .filter(|_| !f.from_outer.grant_mismatch.get())
        .map(Judged::under)
        .unwrap_or_default();
    let allowed_pattern = if f.notes.is_empty() {
        None
    } else {
        pattern_scan_allows(&gate.read_state(times))
    };
    // The served floor, until run 3 stamps a hook's note (decision D6): a hook before the verb that was served a held row
    // leaves no note in the refusal's commit either.
    let notes: &[HookNote] = if f.hooks_floor.is_some() {
        &[]
    } else {
        &f.notes
    };
    let named_key = crate::effect::IntentKey {
        call: f.call,
        number: 0,
    };
    let named_refusal = if f
        .waited
        .as_ref()
        .is_some_and(|w| w.inner == named_key.awaited())
        && gate.has_named_attempt(named_key)
    {
        held::put_named_refusal(
            &gate.store.snapshot(),
            f.call,
            place,
            held::NamedRefusal {
                request: f.request,
                word: refusal.word.clone(),
                why: refusal.why.clone(),
            },
        )
    } else {
        Batch::new()
    };
    let batch = bookkeeping
        .and(named_refusal)
        .and(give_back(gate, f, times))
        .and(f.ends_the_wait(&gate.store.snapshot(), Some(&refusal.word), None))
        .and(measurement::row(
            f,
            place,
            notes,
            allowed_pattern.as_ref(),
            &[],
            &[],
            false,
        ))
        .and(seed_kept(f, place));
    let (mut batch, ends_inner) = end_awaited_inner(gate, f, &refusal.word, stage, batch, times);
    if (ends_inner && f.resumed.is_some()) || f.waited.is_some() {
        batch = batch.and(run_cut::delete_pending_launch(
            &gate.store.snapshot(),
            f.call,
        ));
    }
    let plan = CommitPlan {
        header: f.header(place, under),
        end: ReceiptEnd::Refused,
        word: Some(refusal.word.clone()),
        batch,
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: f.cleared_by_a_refusal(),
        keep_answer: None,
    };
    let refusal_ctx = refusal_measure_ctx(gate, f, judged, place, times);
    let landed = if ends_inner {
        commit::commit_measured_at(
            gate,
            plan,
            times,
            Some(f.request),
            commit::Said::default(),
            refusal_ctx,
        )
        .map(|done| done.receipt)
    } else {
        land_refusal(gate, f, plan, refusal_ctx, times)
    };
    match landed {
        Ok(receipt) => CallAnswer::Refused {
            refusal,
            receipt: Some(receipt),
        },
        Err(r) => unstored(r),
    }
}

/// A resumed act that is refused after the yes ends with that refusal: the yes was spent on it (its settled marker
/// is cleared by the refusal's commit), so nothing would ever run it again, and its caller, told "held" for ever,
/// could not learn its end (TEAM-27: an Owner's request to enrol a fresh key for a person whose last key was
/// ended, held on the keys guard, answered, and refused `people.no_voucher` by the vault). So: the inner act an
/// outer act waits on (that pair would wait for ever), an act its own BODY refuses (TRUST-N8: the yes ran it on
/// the frame it was asked about, and a frame its pack refused is kept nowhere), and an act the vault refuses (a
/// judgement or a write) all end here. "Sign this first" from the vault leaves it held as before (the device's
/// /// signature may still come), and a stale write is not refused here (`stale`). Its refusal's commit is its end:
/// the held row leaves with its frame, its ask is closed, the key of its call keeps the refusal for the same
/// request told again (`call_key::rows`), and the outer act's next run is owed with the refusal's word, which the
/// outer body's same call is then refused with (`waiting::inner_decided`).
fn end_awaited_inner(
    gate: &Gate,
    f: &Flight,
    word: &Name,
    stage: Stage,
    batch: Batch,
    times: Times,
) -> (Batch, bool) {
    let Some((held, version)) = &f.resumed else {
        return (batch, false);
    };
    let read = gate.read_state(times);
    // TRUST-N7 4b (a row held before 4a): a resumed act whose own pack can no longer read its frame ends here too,
    // and the frame leaves with its held row.
    let unreadable =
        matches!(&f.row.body, VerbBody::Pack(body) if !body.reads_input(&held.verb, &f.input));
    if *word == crate::words::SIGN_THIS_FIRST
        && read_waiting(&read.snapshot, &held.id).is_none()
        && !unreadable
        && stage != Stage::Body
    {
        return (batch, false);
    }
    let key = held_key(&held.id);
    let close = held::close_ask(&read, held, &here(gate, times)).unwrap_or_default();
    let release_opening = opening::release_if_held(&read.snapshot, held);
    let clear_pack_batch_once = pack_batch_once::clear_record(&read.snapshot, &held.id);
    let clear_setting_proposal = setting_proposal::clear_record(&read.snapshot, &held.id);
    let release_quote = crate::meter::release_quote_hold(&read.snapshot, &held.id);
    let clear_hook_asks = held::clear_hook_asks(&read.snapshot, &held.id);
    let ended = batch
        .and(close)
        .and(release_opening)
        .and(clear_pack_batch_once)
        .and(clear_setting_proposal)
        .and(release_quote)
        .and(clear_hook_asks)
        .expect(key.clone(), Expected::Version(*version))
        .delete(key);
    (
        waiting::inner_decided(&read.snapshot, &held.id, Some(word), None, ended),
        true,
    )
}

/// A waiting act whose verb has left the table of verbs (its pack was removed) cannot run again. It
/// ends dropped, from its frozen row alone: a receipt under its own call, its row gone, the key of
/// its call ended, and the tick's marker cleared in the same commit.
/// `why`: the refusal it ends with when its door says more than "the verb left" (a fill whose bound row is gone).
fn drop_waiting(
    gate: &mut Gate,
    inner: HeldId,
    row: WaitingAct,
    version: Id,
    clear: Vec<Marker>,
    why: Option<Refusal>,
    times: Times,
) -> CallAnswer {
    let refusal = why.unwrap_or_else(|| {
        Refusal::new(
            crate::words::NO_SUCH_VERB,
            format!(
                "the waiting act's verb {} is no longer in the table of verbs; the act is dropped",
                row.verb
            ),
        )
    });
    if let Err(r) = GATE_LIFE.go(ActState::Held, ActMove::Drop, ActState::Dropped) {
        return unstored(r);
    }
    crate::effect::duplex::abort_for_wait(gate, inner);
    let key = waiting_key(&inner);
    let actor = row.actor.thaw().holder();
    let plan = CommitPlan {
        header: ActHeader {
            call: row.call,
            verb: row.verb.clone(),
            actor,
            for_whom: row.for_whom.unwrap_or(actor),
            place: row.at,
            under: Vec::new(),
            origin: row.origin.thaw(),
            proved: None,
        },
        end: ReceiptEnd::Dropped,
        word: Some(refusal.word.clone()),
        // A wait two deep: an act that waits on this one is owed its next run, with this drop's word.
        batch: {
            let snapshot = gate.store.snapshot();
            let propagate = if held::is_policy_re_refused(&snapshot, &inner) {
                held::put_policy_hold(
                    &snapshot,
                    judge::held_of(row.call),
                    row.at,
                    held::PolicyHoldState::ReRefused,
                )
            } else {
                Batch::new()
            };
            waiting::inner_decided(
                &snapshot,
                &judge::held_of(row.call),
                Some(&refusal.word),
                None,
                {
                    let base = Batch::new()
                        .expect(key.clone(), Expected::Version(version))
                        .delete(key);
                    if waiting::read_waiting_program(&snapshot, &inner).is_some() {
                        base.delete(waiting::waiting_program_key(&inner))
                    } else {
                        base
                    }
                }
                .and(propagate)
                .and(run_cut::delete_pending_launch(&snapshot, row.call)),
            )
        },
        arrived: Vec::new(),
        acts: Vec::new(),
        clear,
        keep_answer: None,
    };
    let mut drop_ctx = commit::run_measure::CallContext::for_request(row.request);
    drop_ctx.held_id = Some(judge::held_of(row.call));
    let receipt = commit::commit_measured_at(
        gate,
        plan,
        times,
        Some(row.request),
        commit::Said::default(),
        drop_ctx,
    )
    .ok()
    .map(|done| done.receipt);
    // The inner acts this act's body left held (the one it waited on, and any other) end with it.
    end_inner_acts_of(gate, row.call, times);
    CallAnswer::Refused { refusal, receipt }
}

/// The hold of a refused act, given back in the refusal's commit (the effect is known not to have
/// happened). A hold that cannot be given back stays held; Line's `tick` settles it late. So does the hold of an act
/// whose paid read may have been paid (need WEB-N2; LN-5): the act run again is handed the read's first answer and
/// settles its hold at the true cost.
fn give_back(gate: &Gate, f: &Flight, times: Times) -> Batch {
    let Some(hold) = f.hold.filter(|_| gate.metered.is_none()) else {
        return Batch::new();
    };
    let read = gate.read_state(times);
    if crate::effect::may_have_paid(&read.snapshot, &f.call) {
        return Batch::new();
    }
    let here = ThisMachine {
        machine: MachineId(gate.machine),
        machines: &read.folded.machine,
    };
    core_line::give_back(&read.snapshot, &here, &hold, NotHappened::RefusedBeforeSent)
        .unwrap_or_default()
}

/// Decodes an optional `OutcomeTold` call id from `Origin::Outcome` args.
fn outcome_of_call_arg(origin: &Origin, args: &[u8]) -> Option<CallId> {
    if !matches!(origin, Origin::Outcome { .. }) {
        return None;
    }
    postcard::from_bytes::<core_pack_api::OutcomeTold>(args)
        .ok()
        .map(|told| CallId(told.act))
}

fn refusal_measure_ctx(
    gate: &Gate,
    f: &Flight,
    judged: Option<&Judged>,
    place: Place,
    times: Times,
) -> commit::run_measure::CallContext {
    let snap = gate.store.snapshot();
    let outer_read = match &f.origin {
        Origin::Nested { read: above, .. } => above
            .iter()
            .map(|(k, v)| (k.clone(), *v, snap.get(k).map_or(place, |r| r.place)))
            .collect(),
        _ => Vec::new(),
    };
    let read = gate.read_state(times);
    let active_cut = run_cut::cut_for(&read, f).ok().flatten();
    commit::run_measure::CallContext {
        request_digest: f.request,
        output_digest: None,
        is_read: !f.row.entry.decl.is_write(),
        is_plain_read: false,
        is_money_hold: false,
        is_wait_call: false,
        has_prior_stage: true,
        producer: None,
        agent_id: active_cut
            .as_ref()
            .map(|a| a.record.agent)
            .or_else(|| run_cut::agent_run_of(&read, f, active_cut.as_ref()).map(|r| r.agent)),
        work_of_try: f
            .work_of_try()
            .or_else(|| active_cut.as_ref().map(|a| core_run::WorkId(a.record.work))),
        served: Vec::new(),
        inner_read: Vec::new(),
        outer_read,
        run_facts: Vec::new(),
        held_id: f.resumed.as_ref().map(|(h, _)| h.id),
        ask_id: f.resumed.as_ref().map(|(h, _)| h.ask),
        outcome_of_call: judged.and_then(|j| outcome_of_call_arg(&f.origin, &j.input.args)),
    }
}

/// Lands a refusal's plan. A fresh act writes it with the key of its call (an open stage of the
/// same request ends with it); a resumed act without, so its key stays "held" with its held row.
fn land_refusal(
    gate: &mut Gate,
    f: &Flight,
    plan: CommitPlan,
    ctx: commit::run_measure::CallContext,
    times: Times,
) -> Result<Receipt, Refusal> {
    let made = made_with::kept(&gate.store.snapshot(), f);
    let request = f.resumed.is_none().then_some(f.request);
    commit::commit_measured_at(gate, plan, times, request, made.into(), ctx)
        .map(|done| done.receipt)
}

/// After the commit landed: with no root, the folded state is made again from the rows (they ARE
/// the state); when the catalogue changed, the tables are built again.
fn after_commit(gate: &mut Gate, done: &CommitDone, times: Times) {
    let changed = |prefix: &Name| {
        done.receipt
            .changed
            .iter()
            .any(|k| k.table.is_under(prefix))
    };
    // TRIAL[gate-g6-9]: with no root the parts are made from rows, and the commit door moves the folded state only through signed acts; so after a commit that touched a part's rows the Gate makes every part again from rows (a scan of Memory's entities, Grant's, Setting's tables).
    let parts = [
        Name::new("grant"),
        Name::new("setting"),
        Name::new("machine"),
        Name::new("scope"),
        core_rows::memory::TABLE_ENTITY,
    ];
    if !gate.folded.rooted && parts.iter().any(changed) {
        let read = gate.read_state(times);
        let cx = crate::folded::FoldContext::of(&read);
        // The keyed fold, as at `open`: one signing key names this machine (card T26), so a vault with no root does not
        // get a second name for its one machine after a call that changed a part's rows.
        if let Ok(next) = gate.with_mldsa87(|| crate::open::fold_at_open(&read.snapshot, &cx)) {
            let before = std::mem::replace(&mut gate.folded, std::sync::Arc::new(next));
            gate.end_organs_of_ended_grants(&before);
        }
    }
    if changed(&core_pack::TABLE_CATALOGUE) {
        // A stub in this copy (`gate.not_built`): ignored, as the brief says.
        let _ = crate::open::rebuild_tables(gate, times);
    }
}

opened! {
/// A held act whose ask settled with a go: the act goes on from "go" (GA-4: admitted at most
/// once, for the exact effect that was asked about; the answer is spent in the act's commit).
#[cfg_attr(not(test), allow(dead_code, reason = "the fixed seam; tick resumes through resume_held_clearing"))]
pub fn resume_held(gate: &mut Gate, held: HeldId, times: Times) -> CallAnswer {
    resume_held_clearing(gate, held, Vec::new(), times)
}
}

opened! {
/// Parks a direct call for a missing power through [`held::hold_for_power`] (for
/// `core-gate-tests` integration proofs).
#[cfg_attr(not(test), allow(dead_code))]
pub fn hold_direct_for_power(
    gate: &mut Gate,
    req: CallReq,
    times: Times,
    reason: Option<&str>,
) -> CallAnswer {
    let read = gate.read_state(times);
    let Some(row) = read.verbs.get(&req.verb).cloned() else {
        return CallAnswer::Refused {
            refusal: Refusal::new(
                crate::words::NO_SUCH_VERB,
                format!("no verb {} is registered", req.verb),
            ),
            receipt: None,
        };
    };
    let actor = match judge::prove_actor(
        &read,
        &req,
        &Origin::Host,
        &gate.challenge_for(req.call, times),
    ) {
        Ok(a) => a,
        Err(refusal) => {
            return CallAnswer::Refused {
                refusal,
                receipt: None,
            };
        }
    };
    let ProvedActor::Person(proved) = &actor else {
        return CallAnswer::Refused {
            refusal: Refusal::new(
                core_checkin::words::OTHER_ACT,
                "hold_direct_for_power requires a proved person caller",
            ),
            receipt: None,
        };
    };
    let requester = proved.person;
    let request = commit::request_digest(&req, &actor.holder());
    let eff_input = judge::read_input(&row.entry.decl, &req).ok();
    let eff_place = eff_input.as_ref().map(|inp| inp.place).unwrap_or(req.place);
    let is_setting_pin = eff_input
        .as_ref()
        .is_some_and(|inp| judge::setting_pin_target(&req.verb, &inp.args).is_some());
    let reach = if is_setting_pin {
        core_decls::grant::Reach::Vault
    } else {
        core_gate_read::opening::normalize_reach(core_decls::grant::Reach::At(eff_place))
    };
    let decl = &row.entry.decl;
    let risky = decl.effects.iter().any(|e| {
        GuardedEffect::of_name(e).is_some()
            || read.tables.effects.get(e).is_some_and(|d| d.guarded)
    }) || matches!(
        &decl.access,
        core_pack_api::Access::Write { class, .. }
            if *class == core_checkin::classes::ERASE
                || *class == core_checkin::classes::OWNERSHIP_TRANSFER
                || *class == core_checkin::classes::WIDEN_OTHERS_GRANT
                || *class == core_checkin::classes::VAULT_DELETE
                || *class == core_checkin::classes::SIGN_AS_VAULT
    );
    let power = decl.power.clone();
    let cause = if risky {
        core_checkin::RiskCause::RiskyPower
    } else {
        core_checkin::RiskCause::MissingPower
    };
    let legacy_key = None;
    let flight = Flight {
        call: req.call,
        row: row.clone(),
        origin: Origin::Host,
        actor,
        request,
        input: req.input,
        place: eff_place,
        for_whom: req.for_whom,
        resumed: None,
        hold: None,
        clear: Vec::new(),
        waited: None,
        notes: Vec::new(),
        from_outer: FromOuter::default(),
        heard: None,
        hooks_floor: None,
    };
    let hold = held::PowerHold {
        requester,
        power,
        cause,
        legacy_key,
        effective_place: eff_place,
        reach,
        reaches: row.entry.decl.effects.iter().cloned().collect(),
        reason: reason.map(str::to_owned),
        source: core_gate_read::opening::OpeningSource::Direct,
        program_meta: None,
        attached: true,
        independent_wait: false,
        wrap_opening_outcome: false,
        under: Vec::new(),
        seq: read.snapshot.seq(),
        plan_and_ladder: None,
        caller_view: None,
        callee_view: None,
        bound_selection: Vec::new(),
    };
    held::hold_for_power(gate, &read, &flight, &hold, times)
}
}

/// [`resume_held`], with the markers that settled it (Check-in's `checkin.settled`) cleared in the
/// commit that ends the act: the answer's spend, the act's rows and the marker's clear are one
/// commit (tick-4). A marker written again meanwhile is no longer the one taken: the Store refuses
/// that commit whole and the next tick resumes again (ST-3).
pub(crate) fn resume_held_clearing(
    gate: &mut Gate,
    held: HeldId,
    clear: Vec<Marker>,
    times: Times,
) -> CallAnswer {
    resume_held_step(gate, held, clear, times).0
}

/// True when the held act `held` is still held and its ask holds a go that this act may spend (Check-in's own check,
/// as the resume makes it): the act was approved and has not landed.
fn yes_holds_for(gate: &Gate, held: HeldId, times: Times) -> bool {
    let view = gate.store.snapshot();
    read_held(&view, &held).is_some_and(|(row, _)| {
        core_checkin::spend(&view, row.ask, row.id.0, row.effect, &here(gate, times)).is_ok()
    })
}

/// [`resume_held_step`] as the tick resumes a held act on its yes: under the act's own call (when no host's call runs
/// now), so that an act a key on its caller's own device must sign is framed for that call and stays held, its yes
/// not spent, for the caller's next telling of the call (q58). The frames stay while the answer still asks for them.
pub(crate) fn resume_held_on_its_yes(
    gate: &mut Gate,
    held: HeldId,
    clear: Vec<Marker>,
    times: Times,
) -> (CallAnswer, Vec<AskedToRead>) {
    let call = read_held(&gate.store.snapshot(), &held)
        .map(|(row, _)| row.call)
        .filter(|call| gate.own_key.runs_if_idle(*call));
    let out = resume_held_step(gate, held, clear, times);
    if let Some(call) = call {
        gate.own_key.ran(call, waits_for_its_device(&out.0));
    }
    out
}

/// The answer of an act that waits for its caller's own device to sign: nothing was written.
pub(crate) fn waits_for_its_device(answer: &CallAnswer) -> bool {
    matches!(answer, CallAnswer::Refused { refusal, receipt: None } if refusal.word == crate::words::SIGN_THIS_FIRST)
}

/// [`resume_held_clearing`] for a held act that is a step of a try: the answer, and what the body
/// said its try was asked to read (as [`run_step`]).
pub(crate) fn resume_held_step(
    gate: &mut Gate,
    held: HeldId,
    clear: Vec<Marker>,
    times: Times,
) -> (CallAnswer, Vec<AskedToRead>) {
    let mut asked = Vec::new();
    let answer = resume_held_asked(gate, held, clear, times, &mut asked);
    (answer, asked)
}

/// The one check of a held act's rows at its yes, for the tick and for every resume (need MQ-N9): the rows it is
/// bound to or was made from stand on the snapshot as the ask froze them (`FrozenOrigin::rows_stand`), and every row
/// its call named stands as the caller's view gave it at the ask, read through the caller's view of the act judged
/// again on `read` (a row the caller cannot read counts as not there at both ends, so neither end tells of it). A judgement that refuses, or a verb that left the table, says nothing here: the door refuses the act with
/// its own word.
pub(crate) fn held_rows_stand(gate: &Gate, read: &ReadState, row: &HeldAct) -> bool {
    if !row.origin.rows_stand(&read.snapshot) {
        return false;
    }
    let Some(verb) = read.verbs.get(&row.verb).filter(|_| {
        !row.origin.named_rows().is_empty()
            || row.origin.callee_rows().is_some()
            || row.origin.run_bound().is_some_and(|b| b.subject.is_some())
    }) else {
        return true;
    };
    let resumed = if held::power::is_direct_once_power_resume(read, row)
        || opening::resume::program_opening_meta(read, row).is_some()
    {
        read_held(&read.snapshot, &row.id).map(|(_, version)| (row.clone(), version))
    } else {
        None
    };
    let flight = Flight {
        call: row.call,
        row: verb.clone(),
        origin: row.origin.thaw(),
        actor: row.actor.thaw(),
        request: row.request,
        input: row.input.clone(),
        place: row.place,
        for_whom: row.for_whom,
        resumed,
        hold: None,
        clear: Vec::new(),
        waited: None,
        notes: Vec::new(),
        from_outer: FromOuter::of_row_in(&row.origin, read),
        heard: None,
        hooks_floor: None,
    };
    let active_cut = run_cut::cut_for(read, &flight).ok().flatten();
    judge_flight(gate, read, &flight, false).map_or(true, |judged| {
        let caller_view = run_cut::apply_sight(
            judged.callers_view(read, flight.from_outer.by_pack.as_ref()),
            active_cut.as_ref(),
        );
        let callee_view = run_cut::apply_sight(judged.view(read), active_cut.as_ref());
        row.origin.named_rows_stand(&caller_view, &callee_view)
    })
}

fn resume_held_asked(
    gate: &mut Gate,
    held: HeldId,
    clear: Vec<Marker>,
    times: Times,
    asked: &mut Vec<AskedToRead>,
) -> CallAnswer {
    let read = gate.read_state(times);
    if let Err(r) = vault_serves(&read) {
        return unstored(r);
    }
    let Some((row, version)) = read_held(&read.snapshot, &held) else {
        return unstored(Refusal::new(
            crate::words::HELD_ACT_GONE,
            "the held act is not there, or was admitted already",
        ));
    };
    let Some(verb) = read.verbs.get(&row.verb).cloned() else {
        return unstored(Refusal::new(
            crate::words::NO_SUCH_VERB,
            format!(
                "the held act's verb {} is no longer in the table of verbs",
                row.verb
            ),
        ));
    };
    // The same check of who may call as a fresh call's: a verb that became an entry only the core calls while the
    // act was held is no verb for the caller who was held.
    if let Err(r) = callers_admit(&verb.entry.decl, &verb.owner, &row.origin.thaw()) {
        return unstored(r);
    }
    // Settled with a go, for exactly this act and this effect: Check-in's own check, on the ask's
    // row as read now (its batch is made again on the newest state at the write).
    if let Err(r) = core_checkin::spend(
        &read.snapshot,
        row.ask,
        row.id.0,
        row.effect,
        &here(gate, times),
    ) {
        return unstored(r);
    }
    // Need MQ-N9 on every resume path (the tick's, the fixed seam's, `run_step` under `Origin::HeldResume`): a row the
    // call is bound to or was made from that no longer stands as the ask froze it, on the snapshot this resume reads,
    // or a row it named that no longer stands so in the CALLER'S view (the resumed act judged again; a row the caller
    // cannot read counts as not there at both ends), ends the act with the word of a changed envelope; the yes runs
    // nothing. Dropped as the tick drops it (no marker cleared here: the withdrawn go owes the settled marker again,
    // and the next tick clears it alone). A judgement that refuses is the door's below, with its own word.
    if !held_rows_stand(gate, &read, &row) {
        let refusal = nested::bound_row_changed();
        return match drop_held_clearing(gate, held, refusal.word.clone(), Vec::new(), times) {
            Ok(receipt) => CallAnswer::Refused {
                refusal,
                receipt: Some(receipt),
            },
            Err(r) => unstored(r),
        };
    }
    if !row.origin.opening_meta().is_some_and(|m| m.reheld_ordinary)
        && let Ok((ask, _)) = core_checkin::read_ask(&read.snapshot, row.ask)
        && core_checkin::ask::opening::is_opening(&ask)
    {
        return opening::resume::resume_opening(
            gate, &read, row, version, verb, ask, clear, times, asked,
        );
    }
    if let Some(answer) =
        setting_proposal::try_resume(gate, &read, &row, version, &verb, &clear, times, asked)
    {
        return answer;
    }
    if let Err(r) = GATE_LIFE.go(ActState::Held, ActMove::Resume, ActState::Go) {
        return unstored(r);
    }
    // The pack whose body called the held act is still its caller at the resume.
    let mut from_outer = FromOuter::of_row_in(&row.origin, &read);
    let actor = row.actor.thaw();
    let pending_cut = run_cut::read_pending_launch(
        &read.snapshot,
        row.call,
        row.request,
        &row.verb,
        actor.holder(),
    );
    let scoped_cut_lost = from_outer.run_cut.is_none()
        && matches!(
            from_outer.scope,
            Some(session::RunScope::Work { work, .. })
                if run_cut::prior_cut_for_work(&read.snapshot, core_run::WorkId(work))
                    .map_or(true, |p| p.is_some())
        );
    let resume_cut_err = match pending_cut {
        Ok(Some(pending)) => {
            from_outer.launch_cut = Some(pending.cut);
            from_outer.launch_hold_ceiling = Some(pending.hold_ceiling);
            from_outer.original_launch_place = Some(pending.launch_place);
            None
        }
        Ok(None) if scoped_cut_lost => Some(run_cut::run_narrowed()),
        Ok(None) => None,
        Err(r) => Some(r),
    };
    let flight = Flight {
        call: row.call,
        row: verb,
        origin: row.origin.thaw(),
        actor,
        request: row.request,
        input: row.input.clone(),
        place: row.place,
        for_whom: row.for_whom,
        resumed: Some((row, version)),
        hold: None,
        clear,
        waited: None,
        notes: Vec::new(),
        from_outer,
        heard: None,
        hooks_floor: None,
    };
    if let Some(r) = resume_cut_err {
        return refuse(gate, &flight, None, r, Stage::Judging, times);
    }
    // Need G1: a held fill passes the door of a fresh port call again. Refused, it ends with the word (an outer act
    // that waits on it is told), it is not left held on a route that closed.
    if let Err(r) = nested::port_door_again(gate, &read, &flight.origin, &flight.row.owner) {
        return refuse(gate, &flight, None, r, Stage::Judging, times);
    }
    let quote_hold = match crate::meter::read_quote_hold(&read.snapshot, &held) {
        Ok(qh) => qh,
        Err(r) => return refuse(gate, &flight, None, r, Stage::Judging, times),
    };
    if let Some((qh, _)) = quote_hold {
        if times.authority >= qh.quoted.expiry || times.authority >= qh.quoted.absolute_end {
            let refusal = crate::meter::expired_refusal();
            return match drop_held_clearing(gate, held, refusal.word.clone(), flight.clear, times) {
                Ok(receipt) => CallAnswer::Refused {
                    refusal,
                    receipt: Some(receipt),
                },
                Err(r) => unstored(r),
            };
        }
        let prev = gate.quoted_call.replace(crate::meter::ActiveQuote {
            call: flight.call,
            quoted: qh.quoted,
            by_standing: false,
        });
        let answer = go_on(gate, flight, times, asked);
        gate.quoted_call = prev;
        return answer;
    }
    go_on(gate, flight, times, asked)
}

/// Resume a waiting quote-bound held act when a matching live standing permission now covers it.
/// Returns `None` if no matching live standing permission covers the act yet (leaving the ask
/// untouched); returns `Some((answer, asked))` if standing permission attempted resume.
pub(crate) fn resume_quote_by_standing(
    gate: &mut Gate,
    held: HeldId,
    times: Times,
) -> Option<(CallAnswer, Vec<AskedToRead>)> {
    let read = gate.read_state(times);
    if vault_serves(&read).is_err() {
        return None;
    }
    let (row, version) = read_held(&read.snapshot, &held)?;
    let (qh, _) = crate::meter::read_quote_hold(&read.snapshot, &held).ok()??;
    if !held::read_hook_asks(&read.snapshot, &row.id).is_empty() {
        return None;
    }
    let (ask, _) = core_checkin::read_ask(&read.snapshot, row.ask).ok()?;
    if !ask.state.is_waiting()
        || ask.state == core_checkin::AskState::HeldByObjection
        || !ask.objections.is_empty()
        || ask.window_ends.is_some()
        || !ask.votes.is_empty()
        || ask.settlement.is_some()
        || ask.cutoff.is_some_and(|c| c <= times.authority)
        || times.authority >= qh.quoted.expiry
        || times.authority >= qh.quoted.absolute_end
    {
        return None;
    }
    let verb = read.verbs.get(&row.verb).cloned()?;
    if callers_admit(&verb.entry.decl, &verb.owner, &row.origin.thaw()).is_err() {
        return None;
    }
    let probe_flight = Flight {
        call: row.call,
        row: verb.clone(),
        origin: row.origin.thaw(),
        actor: row.actor.thaw(),
        request: row.request,
        input: row.input.clone(),
        place: row.place,
        for_whom: row.for_whom,
        resumed: None,
        hold: None,
        clear: Vec::new(),
        waited: None,
        notes: Vec::new(),
        from_outer: FromOuter::of_row(&row.origin),
        heard: None,
        hooks_floor: None,
    };
    let judged = judge_flight(gate, &read, &probe_flight, true).ok()?;
    if !crate::meter::is_standing_go(
        &judged.wait,
        &probe_flight.origin,
        &probe_flight.actor,
        &read,
    ) || judged.power.is_proposal_grant()
    {
        return None;
    }
    if core_checkin::close_covered_by_standing(
        &read.snapshot,
        row.ask,
        row.id.0,
        row.effect,
        &here(gate, times),
    )
    .is_err()
    {
        return None;
    }
    let mut asked = Vec::new();
    if !held_rows_stand(gate, &read, &row) {
        let refusal = nested::bound_row_changed();
        let ans = match drop_held_clearing(gate, held, refusal.word.clone(), Vec::new(), times) {
            Ok(receipt) => CallAnswer::Refused {
                refusal,
                receipt: Some(receipt),
            },
            Err(r) => unstored(r),
        };
        return Some((ans, asked));
    }
    if let Err(r) = GATE_LIFE.go(ActState::Held, ActMove::Resume, ActState::Go) {
        return Some((unstored(r), asked));
    }
    let mut clear = Vec::new();
    for (work, key) in core_checkin::owed_markers(row.ask) {
        clear.extend(
            gate.store
                .markers(&work)
                .into_iter()
                .filter(|m| m.key == key),
        );
    }
    let from_outer = FromOuter::of_row_in(&row.origin, &read);
    let flight = Flight {
        call: row.call,
        row: verb,
        origin: row.origin.thaw(),
        actor: row.actor.thaw(),
        request: row.request,
        input: row.input.clone(),
        place: row.place,
        for_whom: row.for_whom,
        resumed: Some((row, version)),
        hold: None,
        clear,
        waited: None,
        notes: Vec::new(),
        from_outer,
        heard: None,
        hooks_floor: None,
    };
    if let Err(r) = nested::port_door_again(gate, &read, &flight.origin, &flight.row.owner) {
        return Some((refuse(gate, &flight, None, r, Stage::Judging, times), asked));
    }
    let prev = gate.quoted_call.replace(crate::meter::ActiveQuote {
        call: flight.call,
        quoted: qh.quoted,
        by_standing: true,
    });
    let answer = go_on(gate, flight, times, &mut asked);
    gate.quoted_call = prev;
    Some((answer, asked))
}

opened! {
/// The act that waits on the held act `inner`, now that `inner` is decided: its body runs again, as
/// the act that was proved and called, judged again on today's state (its Grant is live; it asks
/// nobody again). The commit that ends it removes its row and clears `clear` (the tick's marker).
/// With what the body said its try was asked to read, as [`run_step`].
pub fn run_again(gate: &mut Gate, inner: HeldId, clear: Vec<Marker>, times: Times) -> (CallAnswer, Vec<AskedToRead>) {
    let mut asked = Vec::new();
    let read = gate.read_state(times);
    if let Err(r) = vault_serves(&read) {
        return (unstored(r), asked);
    }
    let Some((row, version)) = read_waiting(&read.snapshot, &inner) else {
        return (unstored(Refusal::new(crate::words::HELD_ACT_GONE, "no act waits on that inner act, or it was run again already")), asked);
    };
    // A still-denied policy after an approval is not a failed offer. Propagate
    // the stop up the waiting chain without asking a caller to choose again.
    if row.inner_dropped.as_ref() == Some(&crate::budget::unavailable().word)
        && held::is_policy_re_refused(&read.snapshot, &inner)
    {
        return (drop_waiting(gate, inner, row, version, clear, Some(crate::budget::unavailable()), times), asked);
    }
    let Some(verb) = read.verbs.get(&row.verb).cloned() else {
        return (drop_waiting(gate, inner, row, version, clear, None, times), asked);
    };
    // As for a held act: a verb that is now an entry only the core calls is no verb for the act that waited.
    if let Err(r) = callers_admit(&verb.entry.decl, &verb.owner, &row.origin.thaw()).and_then(|_| nested::port_door_again(gate, &read, &row.origin.thaw(), &verb.owner)) {
        // A fill whose bound row is gone or changed ends with that word; any other closed door ends as a verb that left.
        let why = (r.word == crate::effect::words::ENVELOPE_CHANGED).then_some(r);
        return (drop_waiting(gate, inner, row, version, clear, why, times), asked);
    }
    // An answer handed to this act that was made from a row which was erased, or redacted since it was served, is
    // handed to no body: the act ends here, and the answer leaves with its row.
    if !row.origin.rows_stand(&read.snapshot)
        || row
            .handed
            .as_ref()
            .is_some_and(|handed| !handed.stands(&read.snapshot))
        || waiting::read_waiting_program(&read.snapshot, &inner)
            .is_some_and(|(_, handed)| !handed.stands(&read.snapshot))
    {
        return (drop_waiting(gate, inner, row, version, clear, Some(nested::bound_row_changed()), times), asked);
    }
    if let Err(r) = GATE_LIFE.go(ActState::Held, ActMove::Resume, ActState::Go) {
        return (unstored(r), asked);
    }
    let mut from_outer = FromOuter::of_row_in(&row.origin, &read);
    let actor = row.actor.thaw();
    let pending_cut = run_cut::read_pending_launch(
        &read.snapshot,
        row.call,
        row.request,
        &row.verb,
        actor.holder(),
    );
    let scoped_cut_lost = from_outer.run_cut.is_none()
        && matches!(
            from_outer.scope,
            Some(session::RunScope::Work { work, .. })
                if run_cut::prior_cut_for_work(&read.snapshot, core_run::WorkId(work))
                    .map_or(true, |p| p.is_some())
        );
    match pending_cut {
        Ok(Some(pending)) => {
            from_outer.launch_cut = Some(pending.cut);
            from_outer.launch_hold_ceiling = Some(pending.hold_ceiling);
            from_outer.original_launch_place = Some(pending.launch_place);
        }
        Ok(None) if scoped_cut_lost => {
            let why = Some(run_cut::run_narrowed());
            return (drop_waiting(gate, inner, row, version, clear, why, times), asked);
        }
        Ok(None) => {}
        Err(r) => {
            return (drop_waiting(gate, inner, row, version, clear, Some(r), times), asked);
        }
    }
    let flight = Flight {
        call: row.call,
        row: verb,
        origin: row.origin.thaw(),
        actor,
        request: row.request,
        input: row.input,
        place: row.place,
        for_whom: row.for_whom,
        resumed: None,
        hold: None,
        clear,
        waited: Some(waiting::Waited {
            key: waiting_key(&inner),
            version,
            inner,
            inner_dropped: row.inner_dropped,
            handed: row.handed,
            random: row.random,
        }),
        notes: Vec::new(),
        from_outer,
        heard: None,
        hooks_floor: None,
    };
    let answer = go_on(gate, flight, times, &mut asked);
    (answer, asked)
}
}

/// For an erase's sweep and for the sweep a redaction owes (the packs' needs CHAN-R5 and TAG-N8): every held or
/// waiting act that is bound to a row which no longer stands as the act was admitted, or whose request may have
/// been made from a row that was erased or redacted since ([`FrozenOrigin::rows_stand`]), ends, and what the Gate
/// kept of it (the request it would run with) leaves `gate.held` and `gate.waiting`. A held act is dropped with its
/// receipt and its ask closed ([`drop_held_clearing`]). An act that waits on an inner act: that inner act is
/// dropped, and the act is run again at once, which drops it at the door of a resumed act
/// ([`nested::port_door_again`]). A drop that refuses does not end the sweep: every other act is still dropped,
/// and the first refusal is the answer. Else: the receipts of the drops.
pub(crate) fn drop_acts_of_rows_gone(
    gate: &mut Gate,
    times: Times,
) -> Result<Vec<Receipt>, Refusal> {
    let word = crate::effect::words::ENVELOPE_CHANGED;
    let read = gate.read_state(times);
    let view = &read.snapshot;
    let held: Vec<HeldId> = view
        .scan(&crate::kinds::TABLE_HELD, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read::<HeldAct>())
        .filter(|act| {
            !act.origin.rows_stand(view)
                || (act.origin.opening_meta().is_some() && !held_rows_stand(gate, &read, act))
        })
        .map(|act| act.id)
        .collect();
    let all_waiting: Vec<(WaitingAct, Id)> = view
        .scan(&crate::kinds::TABLE_WAITING, &[])
        .into_iter()
        .filter_map(|(_, row)| Some((row.read::<WaitingAct>()?, row.version())))
        .collect();
    let waiting: Vec<HeldId> = all_waiting
        .iter()
        .filter(|(act, _)| !act.origin.rows_stand(view))
        .map(|(act, _)| act.inner)
        .collect();
    // An act that waits with an answer handed to it (its inner act ran): when that answer was made from a row which
    // is erased or redacted since, the act is not run again with it; it is dropped, and the answer leaves with its row.
    let handed_from_rows_gone: Vec<(WaitingAct, Id)> = all_waiting
        .into_iter()
        .filter(|(act, _)| {
            !waiting.contains(&act.inner)
                && (act
                    .handed
                    .as_ref()
                    .is_some_and(|handed| !handed.stands(view))
                    || waiting::read_waiting_program(view, &act.inner)
                        .is_some_and(|(_, handed)| !handed.stands(view)))
        })
        .collect();
    drop(read);
    let mut refused = None;
    let mut receipts = Vec::new();
    for (act, version) in handed_from_rows_gone {
        let owed = gate
            .store
            .markers(&crate::kinds::WORK_INNER_DECIDED)
            .into_iter()
            .filter(|marker| marker.key == act.inner.0.to_stored())
            .collect();
        if let CallAnswer::Refused {
            receipt: Some(receipt),
            ..
        } = drop_waiting(
            gate,
            act.inner,
            act,
            version,
            owed,
            Some(nested::bound_row_changed()),
            times,
        ) {
            receipts.push(receipt);
        }
    }
    for id in held {
        match drop_held_clearing(gate, id, word.clone(), Vec::new(), times) {
            Ok(receipt) => receipts.push(receipt),
            Err(r) => drop(refused.get_or_insert(r)),
        }
    }
    for inner in waiting {
        match drop_held_clearing(gate, inner, word.clone(), Vec::new(), times) {
            Ok(receipt) => receipts.push(receipt),
            // The inner act was decided already: the act's next run is owed, and is taken here.
            Err(r) if r.word == crate::words::HELD_ACT_GONE => {}
            Err(r) => {
                refused.get_or_insert(r);
                continue;
            }
        }
        let owed = gate
            .store
            .markers(&crate::kinds::WORK_INNER_DECIDED)
            .into_iter()
            .filter(|marker| marker.key == inner.0.to_stored())
            .collect();
        run_again(gate, inner, owed, times);
    }
    refused.map_or(Ok(receipts), Err)
}

/// A held act whose ask ended without a go (a deny, a let go, a withdrawal, a replacement; its
/// pack switched off): dropped with a receipt, the held row gone, the ask closed.
#[cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "the fixed seam; tick drops through drop_held_clearing"
    )
)]
pub(crate) fn drop_held(
    gate: &mut Gate,
    held: HeldId,
    word: Name,
    times: Times,
) -> Result<Receipt, Refusal> {
    drop_held_clearing(gate, held, word, Vec::new(), times)
}

/// [`drop_held`], with the markers that settled it cleared in the drop's own commit.
pub(crate) fn drop_held_clearing(
    gate: &mut Gate,
    held: HeldId,
    word: Name,
    clear: Vec<Marker>,
    times: Times,
) -> Result<Receipt, Refusal> {
    let read = gate.read_state(times);
    let (row, version) = read_held(&read.snapshot, &held).ok_or_else(|| {
        Refusal::new(
            crate::words::HELD_ACT_GONE,
            "the held act is not there, or was admitted already",
        )
    })?;
    GATE_LIFE.go(ActState::Held, ActMove::Drop, ActState::Dropped)?;
    let close = held::close_ask(&read, &row, &here(gate, times))?
        .and(opening::release_if_held(&read.snapshot, &row))
        .and(pack_batch_once::clear_record(&read.snapshot, &row.id))
        .and(setting_proposal::clear_record(&read.snapshot, &row.id))
        .and(held::clear_hook_asks(&read.snapshot, &row.id))
        .and(crate::meter::release_quote_hold(&read.snapshot, &row.id));
    let key = held_key(&row.id);
    let actor = row.actor.thaw().holder();
    let header = ActHeader {
        call: row.call,
        verb: row.verb.clone(),
        actor,
        for_whom: row.for_whom.unwrap_or(actor),
        place: row.place,
        under: row.under.clone(),
        origin: row.origin.thaw(),
        proved: None,
    };
    let policy_denied = if held::is_policy_hold(&read.snapshot, &row) {
        let effect = crate::effect::IntentKey {
            call: row.call,
            number: 0,
        }
        .sent_under();
        let prior = gate
            .open_egress_decisions(effect, times)
            .ok()
            .and_then(|mut list| list.pop());
        let line = prior.as_ref().and_then(|d| d.line);
        let (policy_version, policy_digest) =
            crate::meter::decision::policy_stamp(gate, &read.snapshot, line);
        let decision = crate::meter::EgressDecision {
            effect,
            call: row.call,
            verb: row.verb.clone(),
            place: row.place,
            person: row.for_whom.unwrap_or(actor).person_id(),
            provider: prior.as_ref().and_then(|d| d.provider.clone()),
            account: prior.as_ref().and_then(|d| d.account.clone()),
            line,
            hold: None,
            quote_amount: prior.as_ref().and_then(|d| d.quote_amount),
            room: prior.as_ref().and_then(|d| d.room),
            shortfall: prior.as_ref().and_then(|d| d.shortfall),
            policy_version,
            policy_digest,
            outcome: crate::meter::EgressOutcome::Denied,
            word: Some(word.clone()),
            at: times.authority,
        };
        let sealed = crate::meter::decision::record_batch(gate, &read, decision)?;
        held::put_policy_hold(
            &read.snapshot,
            row.id,
            row.place,
            held::PolicyHoldState::Denied,
        )
        .and(sealed)
    } else {
        Batch::new()
    };
    let plan = CommitPlan {
        header,
        end: ReceiptEnd::Dropped,
        word: Some(word.clone()),
        batch: waiting::inner_decided(
            &read.snapshot,
            &row.id,
            Some(&word),
            None,
            close
                .expect(key.clone(), Expected::Version(version))
                .delete(key)
                .and(policy_denied),
        )
        .and(seed_spent(&read.snapshot, &row.call))
        .and(run_cut::delete_pending_launch(&read.snapshot, row.call)),
        arrived: Vec::new(),
        acts: Vec::new(),
        clear,
        keep_answer: None,
    };
    // The key of the call keeps the drop, with its receipt (TEAM-27): the same request told again
    // under this call id is told how the act ended; called under a new id, it asks again.
    let mut drop_ctx = commit::run_measure::CallContext::for_request(row.request);
    drop_ctx.held_id = Some(row.id);
    drop_ctx.ask_id = Some(row.ask);
    let receipt = commit::commit_measured_at(
        gate,
        plan,
        times,
        Some(row.request),
        commit::Said::default(),
        drop_ctx,
    )
    .map(|done| done.receipt)?;
    session::retire_dropped_direct(gate, &row.origin, row.call);
    Ok(receipt)
}

fn wake_clock_enrolled(
    place: Place,
    settings: &std::collections::BTreeMap<Name, core_decls::setting::Value>,
) -> bool {
    const KEY_WAKE_CLOCK: Name = Name::new("talk.wake.clock");
    let Some(core_decls::setting::Value::Map(places)) = settings.get(&KEY_WAKE_CLOCK) else {
        return false;
    };
    let core_decls::setting::AtPlace::One(_, core_decls::setting::Value::Map(fields)) =
        core_decls::setting::AtPlace::of(places, &place)
    else {
        return false;
    };
    let positive = |key: &str| match fields.get(key)? {
        core_decls::setting::Value::Int(n) if *n > 0 => u64::try_from(*n).ok(),
        _ => None,
    };
    let gap = positive("gap_s").and_then(|v| v.checked_mul(1_000));
    let deadline = positive("deadline_s").and_then(|v| v.checked_mul(1_000));
    fields.len() == 3 && gap.is_some() && positive("per_hour").is_some() && deadline.is_some()
}

/// True when `person` (already proved live in People) is currently on `room`'s roster at `room`'s
/// own exact `place` (never at a private thread's disjoint place). Fails closed on any missing or
/// corrupt roster.
pub(crate) fn room_at_place_has_member(
    whole: &dyn View,
    people: &core_people::PeoplePart,
    place: Place,
    room: Id,
    person: Id,
) -> Option<bool> {
    let row = whole.get(&RowKey::by_id(core_scope::TABLE_ROOM, room))?;
    let roster = core_scope::room::RoomRoster::from_bytes(&row.body).ok()?;
    if row.place != place || *roster.place() != place {
        return Some(false);
    }
    let implicit = core_gate_read::folded::is_house_room_agent(roster.place(), person, people);
    Some(roster.state_of_with_implicit(&person, implicit) == core_scope::room::RoomState::In)
}

/// True when `place` is disjoint from `room`'s own place, holds one or more private threads that
/// all hang in `room`, and `person` (already proved live in People) is currently in both `room`
/// and every private thread at `place`. Fails closed on any missing or corrupt roster.
pub(crate) fn private_thread_at_place_has_member(
    whole: &dyn View,
    people: &core_people::PeoplePart,
    place: Place,
    room: Id,
    person: Id,
) -> Option<bool> {
    let row = whole.get(&RowKey::by_id(core_scope::TABLE_ROOM, room))?;
    let roster = core_scope::room::RoomRoster::from_bytes(&row.body).ok()?;
    if row.place != *roster.place() || place.stricter(roster.place()).is_some() {
        return Some(false);
    }
    let implicit = core_gate_read::folded::is_house_room_agent(roster.place(), person, people);
    if roster.state_of_with_implicit(&person, implicit) != core_scope::room::RoomState::In {
        return Some(false);
    }
    let rows = core_gate_read::judge::thread_rows_at_place(whole, &place);
    if rows.is_empty() {
        return Some(false);
    }
    let mut matched = false;
    for (_, row) in rows {
        if row.place != place {
            continue;
        }
        let Ok(thread) = core_scope::thread::PrivateThread::from_bytes(&row.body) else {
            return Some(false);
        };
        if *thread.place() != place
            || thread.room() != room
            || thread.state_of(&person) != core_scope::thread::ThreadState::In
        {
            return Some(false);
        }
        matched = true;
    }
    Some(matched)
}

#[cfg(test)]
mod refusal_measure_tests {
    use super::*;
    use crate::commit::run_measure::{CallKind, CallOutcome, measure_for_receipt};
    use crate::core_body::part_b::checkin::OPEN_ASKS;
    use crate::open::{OpenArgs, Start, StoreAt, vault_place};
    use crate::types::{CallAnswer, CallId, CallReq, Ports, ReceiptEnd, Times};
    use core_base::fingerprint::{Id, Purpose};
    use core_decls::grant::Holder;
    use core_pack_api::ActInput;
    use core_people::person::{PersonRow, person_draft};
    use core_people::{PersonId, PersonKind, Presented, Standing};
    use core_rows::scope::Moment;
    use core_rows::store::{Batch, Change, Expected, Stamp};
    use core_secret::Keystore;

    #[test]
    fn refused_read_before_judged_and_on_stale_record_call_kind_read() {
        let t0 = Times {
            recording: Moment(1_000),
            authority: Moment(1_000),
        };
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            ports: Ports::default(),
            start: Start::NoRootYet,
            first_person: "Owner".into(),
            times: t0,
        })
        .expect("vault opens");
        let owner = gate.folded.people.first_person().expect("first person");

        let bob = PersonId::of(&[b"refusal-measure-bob"]);
        let bob_row = PersonRow {
            person: bob,
            kind: PersonKind::Human,
            standing: Standing::In,
            label: "bob".into(),
            first: false,
            face: None,
        };
        let bob_draft = person_draft(&bob_row, vault_place());
        let bob_key = bob_draft.key.clone();
        let stamp = Stamp {
            who: owner.0,
            when: Moment(1_050),
            basis: Id::of(Purpose::new("test.gate.refusal_read"), &[b"add-bob"]),
            machine: gate.machine,
        };
        let committed = gate
            .writer
            .handle
            .apply(Change::from_batch(Batch::new().put(bob_draft), &stamp))
            .expect("bob added");
        gate.folded = std::sync::Arc::new(
            crate::folded::Folded::from_rows(
                &gate.store.snapshot(),
                &crate::folded::FoldContext {
                    tables: &gate.tables,
                    times: Times {
                        recording: Moment(1_050),
                        authority: Moment(1_050),
                    },
                    machine: gate.machine,
                    copy: &gate.copy,
                },
            )
            .expect("refold"),
        );
        std::sync::Arc::make_mut(&mut gate.folded).store_seq = committed.seq;

        let input = ActInput {
            args: postcard::to_allocvec(&()).expect("encode unit"),
            ..ActInput::default()
        }
        .encode();

        // 1. Pre-Judged refusal of a read verb (unauthorized caller) -> CallKind::Read.
        let t1 = Times {
            recording: Moment(1_100),
            authority: Moment(1_100),
        };
        let unauth_req = CallReq {
            call: CallId::of(&[b"unauth-read-call"]),
            verb: OPEN_ASKS,
            input: input.clone(),
            presented: Presented::OneMachine,
            for_whom: Some(Holder::person(bob)),
            place: vault_place(),
        };
        let (refusal, receipt) = match gate.call(unauth_req, t1) {
            CallAnswer::Refused { refusal, receipt } => (refusal, receipt),
            other => panic!("expected Refused for unauthorized read, got {other:?}"),
        };
        assert_eq!(refusal.word, core_grant::words::MISSING_POWER);
        let receipt = receipt.expect("unauthorized read leaves a refusal receipt");
        assert_eq!(receipt.end, ReceiptEnd::Refused);
        let m_unauth = measure_for_receipt(&gate.store.snapshot(), &receipt.id)
            .expect("unauthorized read receipt measured");
        let cm_unauth = m_unauth.call_measure.expect("call_measure present");
        assert_eq!(cm_unauth.outcome, CallOutcome::Refused);
        assert_eq!(cm_unauth.call_kind, CallKind::Read);
        assert!(cm_unauth.is_read);

        // 2. STALE refusal of a read verb via `stale(...)` (where `judged` is None) -> CallKind::Read.
        let t2 = Times {
            recording: Moment(1_200),
            authority: Moment(1_200),
        };
        let stale_req = CallReq {
            call: CallId::of(&[b"stale-read-call"]),
            verb: OPEN_ASKS,
            input,
            presented: Presented::OneMachine,
            for_whom: None,
            place: vault_place(),
        };
        let flight = admit(&gate, stale_req, Origin::Host, FirstProof::default(), t2)
            .unwrap_or_else(|a| panic!("admitted: {a:?}"));
        let read = gate.read_state(t2);
        let judged = judge_flight(&gate, &read, &flight, true).expect("read judged");
        let Ran::Answered(mut out) =
            run_body(&mut gate, &flight, &judged, t2).expect("read body ran")
        else {
            panic!("read body waits on nothing");
        };
        out.bound = Batch::new().expect(bob_key, Expected::Absent);
        let (refusal, receipt) = match write(&mut gate, &flight, &judged, out, Vec::new(), t2) {
            CallAnswer::Refused { refusal, receipt } => (refusal, receipt),
            other => panic!("expected STALE Refused for read verb, got {other:?}"),
        };
        assert_eq!(refusal.word, crate::words::STALE);
        let receipt = receipt.expect("stale read leaves a refusal receipt");
        assert_eq!(receipt.end, ReceiptEnd::Refused);
        assert_eq!(receipt.word, Some(crate::words::STALE));
        let m_stale = measure_for_receipt(&gate.store.snapshot(), &receipt.id)
            .expect("stale read receipt measured");
        let cm_stale = m_stale.call_measure.expect("call_measure present");
        assert_eq!(cm_stale.outcome, CallOutcome::Refused);
        assert_eq!(cm_stale.word, Some(crate::words::STALE));
        assert_eq!(cm_stale.call_kind, CallKind::Read);
        assert!(cm_stale.is_read);
    }
}

#[cfg(test)]
mod security_wave2_tests {
    use super::*;
    use crate::call::invitee::accept_on_own_proof;
    use crate::core_body::part_b::{
        checkin as checkin_verbs, grant as grant_verbs, people as people_verbs,
    };
    use crate::effect::{LookUp, OutsidePort, OutsideRequest, RequestFrame, SendOutcome};
    use crate::open::{OpenArgs, Start, StoreAt, vault_place};
    use crate::types::{CallAnswer, CallId, CallReq, Ports, Times};
    use core_base::fingerprint::{Id, Purpose};
    use core_checkin::{
        Author, Mode, ModeRow, ProofKind as AnswerProof, Reply, Subject, Whom, classes, mode_row_id,
    };
    use core_decls::grant::{Give, GrantKind, Holder, Reach as GrantReach, powers};
    use core_grant::GrantId;
    use core_grant::fold::TakeBack;
    use core_pack::Verdict;
    use core_pack_api::{
        ActContext, ActInput, Answer, Audience, BodyForm, CompiledBody, CoreCalls, Declaration,
        EffectDecl, HookOutcome, HookPoint, Pin, PortCall, PortDecl, PortOperation,
        Reach as PortReach, ShownTo, Undo, VerbDecl, Version,
    };
    use core_people::{PersonId, PersonKind, Presented};
    use core_rows::scope::Moment;
    use core_rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View};
    use core_secret::{KeyHandle, Keystore};
    use serde::Serialize;
    use std::sync::Arc;

    const PLAINPACK: Name = Name::new("plainpack");
    const PLAIN_NOTE: Name = Name::new("plainpack.note");
    const PLAIN_SUMMARY: Name = Name::new("plainpack.summary");
    const PLAIN_STAMP: Name = Name::new("plainpack.stamp");
    const PLAIN_EFFECT: Name = Name::new("plainpack.effect");
    const PLAIN_SEED: Name = Name::new("plainpack.seed");
    const PLAIN_READ_NOTE: Name = Name::new("plainpack.read_note");
    const PLAIN_SHOW_SUMMARY: Name = Name::new("plainpack.show_summary");
    const PLAIN_READ_SUMMARY: Name = Name::new("plainpack.read_summary");

    const OUTPACK: Name = Name::new("outpack");
    const OUTPACK_SEND: Name = Name::new("outpack.send");
    const OUTPACK_SENT: Name = Name::new("outpack.sent");
    const OUTPACK_PORT: Name = Name::new("outpack.port");
    const OUTPACK_OP: Name = Name::new("outpack.port.send");

    const IMPORT_PACK: Name = Name::new("import");
    const IMPORT_SESSION: Name = Name::new("import.session");
    const IMPORT_EFFECT: Name = Name::new("import.effect");

    fn at(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    fn test_id(tag: &str) -> Id {
        Id::of(Purpose::new("test.gate.call.wave2"), &[tag.as_bytes()])
    }

    fn frame<T: Serialize>(args: &T) -> Vec<u8> {
        ActInput {
            args: postcard::to_allocvec(args).expect("args encode"),
            ..ActInput::default()
        }
        .encode()
    }

    fn owner_call_input(
        gate: &mut Gate,
        call_name: &str,
        verb: Name,
        input: Vec<u8>,
        for_whom: Option<Holder>,
        t: Times,
    ) -> CallAnswer {
        let call = CallId::of(&[call_name.as_bytes()]);
        let presented = gate
            .present_signing_key(call, t)
            .expect("owner signing key present");
        gate.call(
            CallReq {
                call,
                verb,
                input,
                presented,
                for_whom,
                place: vault_place(),
            },
            t,
        )
    }

    fn owner_done<T: Serialize>(
        gate: &mut Gate,
        call_name: &str,
        verb: Name,
        args: &T,
        ms: &mut u64,
    ) -> Vec<u8> {
        *ms += 10;
        match owner_call_input(gate, call_name, verb, frame(args), None, at(*ms)) {
            CallAnswer::Done { output, .. } => output,
            CallAnswer::Held { held, .. } => {
                let (row, _) = read_held(&gate.store.snapshot(), &held).expect("held row");
                *ms += 10;
                let a = checkin_verbs::AnswerArgs {
                    ask: row.ask,
                    reply: Reply::ApproveOnce,
                    proof: AnswerProof::ConfirmByHand,
                    effect: row.effect,
                };
                match owner_call_input(
                    gate,
                    &format!("{call_name}:confirm"),
                    checkin_verbs::ANSWER,
                    frame(&a),
                    None,
                    at(*ms),
                ) {
                    CallAnswer::Done { .. } => {}
                    other => panic!("confirm failed: {other:?}"),
                }
                *ms += 10;
                let report = gate.tick(at(*ms), crate::tick::TickBudget::default());
                assert!(report.refused.is_empty(), "{:?}", report.refused);
                Vec::new()
            }
            other => panic!("owner call {call_name} failed: {other:?}"),
        }
    }

    fn dev_call_input(
        gate: &mut Gate,
        keys: &Keystore,
        handle: &KeyHandle,
        call_name: &str,
        verb: Name,
        input: Vec<u8>,
        t: Times,
    ) -> CallAnswer {
        let call = CallId::of(&[call_name.as_bytes()]);
        let message = gate.challenge_for(call, t).message();
        let presented = Presented::Key {
            key: keys.public(handle).expect("dev public key"),
            signature: keys
                .sign(handle, core_people::proof::PURPOSE_CALLER_PROOF, &message)
                .expect("dev signs"),
        };
        gate.call(
            CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: None,
                place: vault_place(),
            },
            t,
        )
    }

    fn install_pack(gate: &mut Gate, decl: &Declaration, ms: &mut u64) {
        let (_, batch) =
            core_pack::install(&gate.store.snapshot(), decl, vault_place()).expect("install");
        *ms += 10;
        let actor = Holder::machine(gate.machine);
        let plan = CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"install", decl.name.as_str().as_bytes(), &ms.to_le_bytes()]),
                verb: Name::new("test.install"),
                actor,
                for_whom: actor,
                place: vault_place(),
                under: Vec::new(),
                origin: Origin::Host,
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch,
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        };
        commit::commit_at(gate, plan, at(*ms)).expect("install commit");

        let verdict = Verdict {
            hash: decl.content_hash(),
            passed: true,
        };
        let batch =
            core_pack::record_verdict(&gate.store.snapshot(), &decl.name, verdict, vault_place())
                .expect("verdict");
        *ms += 10;
        let plan = CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"verdict", decl.name.as_str().as_bytes(), &ms.to_le_bytes()]),
                verb: Name::new("test.verdict"),
                actor,
                for_whom: actor,
                place: vault_place(),
                under: Vec::new(),
                origin: Origin::Host,
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch,
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        };
        commit::commit_at(gate, plan, at(*ms)).expect("verdict commit");
        *ms += 10;
        crate::open::rebuild_tables(gate, at(*ms)).expect("rebuild tables");
    }

    fn invite_person(
        gate: &mut Gate,
        label: &str,
        ms: &mut u64,
    ) -> (PersonId, Keystore, KeyHandle) {
        let out = owner_done(
            gate,
            &format!("invite-{label}"),
            people_verbs::INVITE,
            &people_verbs::InviteArgs {
                kind: PersonKind::Human,
                label: label.into(),
                lasts: 86_400_000,
                by_link: true,
                asks_account: false,
            },
            ms,
        );
        let handed: HandedValue = postcard::from_bytes(&out).expect("handed");
        let invited: people_verbs::Invited = postcard::from_bytes(&handed.answer).expect("invited");
        let mut keys = Keystore::in_memory();
        let handle = keys.generate();
        *ms += 10;
        let accepted = accept_on_own_proof(
            gate,
            &keys,
            &handle,
            invited.invitation,
            handed.value.as_slice().try_into().expect("32 bytes"),
            &format!("accept-{label}"),
            vault_place(),
            at(*ms),
        )
        .expect("accept succeeds");
        assert!(matches!(accepted, CallAnswer::Done { .. }), "{accepted:?}");
        (invited.person, keys, handle)
    }

    fn give_grant(
        gate: &mut Gate,
        label: &str,
        person: PersonId,
        ps: &[Name],
        ms: &mut u64,
    ) -> GrantId {
        let before: Vec<GrantId> = gate.folded.grant.all().map(|(g, _)| g.id).collect();
        let give = Give::new(
            Holder::person(person),
            None,
            ps.iter().cloned().collect(),
            GrantReach::Vault,
            GrantKind::Ordinary,
        );
        owner_done(gate, label, grant_verbs::GIVE, &give, ms);
        gate.folded
            .grant
            .all()
            .map(|(g, _)| g.id)
            .find(|id| !before.contains(id))
            .expect("new grant id present")
    }

    fn take_back(gate: &mut Gate, label: &str, grant: GrantId, ms: &mut u64) {
        owner_done(gate, label, grant_verbs::TAKE_BACK, &TakeBack { grant }, ms);
    }

    fn plainpack_decl() -> Declaration {
        let mut d = Declaration::new(PLAINPACK, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![
            KindDecl::new(PLAIN_NOTE, PLAIN_NOTE, Shape::Table)
                .read_by(ReaderRule::AnyoneInThePlace),
            KindDecl::new(PLAIN_SUMMARY, PLAIN_SUMMARY, Shape::Table),
            KindDecl::new(PLAIN_STAMP, PLAIN_STAMP, Shape::Table),
        ];
        d.effects = vec![EffectDecl {
            name: PLAIN_EFFECT,
            guarded: false,
        }];
        let mk_write = |name: Name| {
            VerbDecl::write(
                name,
                Name::new("plainpack.in"),
                Name::new("plainpack.out"),
                classes::REVERSIBLE_WORK,
                Undo::ByVerb { verb: PLAIN_SEED },
                &[PLAIN_EFFECT],
            )
        };
        let mut show_summary = mk_write(PLAIN_SHOW_SUMMARY);
        show_summary.shows_to = ShownTo::Input {
            people: true,
            contacts: true,
        };
        d.verbs = vec![
            mk_write(PLAIN_SEED),
            mk_write(PLAIN_READ_NOTE),
            show_summary,
            mk_write(PLAIN_READ_SUMMARY),
        ];
        d
    }

    fn note_key() -> RowKey {
        RowKey::by_id(PLAIN_NOTE, test_id("plain-note-1"))
    }

    fn summary_key() -> RowKey {
        RowKey::by_id(PLAIN_SUMMARY, test_id("plain-summary-1"))
    }

    struct PlainPackBody;

    impl CompiledBody for PlainPackBody {
        fn pin(&self) -> Pin {
            plainpack_decl().pin()
        }
        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            view: &dyn View,
            _input: &[u8],
            _core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if *name == PLAIN_SEED {
                let batch = Batch::new()
                    .put(Draft::new(
                        note_key(),
                        PLAIN_NOTE,
                        cx.place,
                        b"plain-note-secret-payload".to_vec(),
                    ))
                    .put(Draft::new(
                        summary_key(),
                        PLAIN_SUMMARY,
                        cx.place,
                        b"summary-body-for-readers".to_vec(),
                    ));
                return Ok(Answer {
                    output: b"seeded".to_vec(),
                    batch,
                    ..Answer::default()
                });
            }
            let target = if *name == PLAIN_READ_NOTE {
                note_key()
            } else if *name == PLAIN_SHOW_SUMMARY || *name == PLAIN_READ_SUMMARY {
                summary_key()
            } else {
                return Err(Refusal::new(Name::new("plainpack.unknown"), "unknown verb"));
            };
            let row = view
                .get(&target)
                .ok_or_else(|| Refusal::new(Name::new("plainpack.missing"), "row not visible"))?;
            let stamp_key = RowKey::by_id(PLAIN_STAMP, cx.act);
            Ok(Answer {
                output: row.body,
                batch: Batch::new().put(Draft::new(
                    stamp_key,
                    PLAIN_STAMP,
                    cx.place,
                    b"ok".to_vec(),
                )),
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn kept_answer_rejects_revoked_plain_row_and_multi_reader_mismatch() {
        let mut ms = 1_000u64;
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![plainpack_decl()],
            bodies: vec![Arc::new(PlainPackBody)],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: at(ms),
        })
        .expect("vault opens");
        install_pack(&mut gate, &plainpack_decl(), &mut ms);
        owner_done(&mut gate, "seed-plain", PLAIN_SEED, &(), &mut ms);

        let (bob, bob_keys, bob_key) = invite_person(&mut gate, "Bob", &mut ms);
        let _bob_act = give_grant(
            &mut gate,
            "give-bob-plain-verbs",
            bob,
            &[PLAIN_READ_NOTE, PLAIN_READ_SUMMARY],
            &mut ms,
        );
        let bob_read_1 = give_grant(&mut gate, "give-bob-read-1", bob, &[powers::READ], &mut ms);

        // --- Part 1: Revoked plain row (non-Memory table, ReaderRule::AnyoneInThePlace) ---
        ms += 10;
        let first_plain = match dev_call_input(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-read-plain-note",
            PLAIN_READ_NOTE,
            frame(&()),
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done for bob reading plain note: {other:?}"),
        };
        assert_eq!(first_plain, b"plain-note-secret-payload");
        let measured = read_measurement(
            &gate.store.snapshot(),
            &CallId::of(&[b"bob-read-plain-note"]),
        )
        .expect("measurement recorded");
        assert!(measured.served.contains(&note_key()));

        // Legitimate repeat while read grant stands returns exact kept answer without writing.
        let seq_before = gate.store.snapshot().seq();
        ms += 10;
        let repeat_ok = match dev_call_input(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-read-plain-note",
            PLAIN_READ_NOTE,
            frame(&()),
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done on authorized repeat: {other:?}"),
        };
        assert_eq!(repeat_ok, first_plain);
        assert_eq!(gate.store.snapshot().seq(), seq_before);

        // Revoke Bob's read grant; the plain row still exists in snapshot, so kept answer MUST be withheld.
        take_back(&mut gate, "revoke-bob-read-1", bob_read_1, &mut ms);
        assert!(
            gate.store.snapshot().get(&note_key()).is_some(),
            "plain row still exists in snapshot"
        );
        let seq_after_revoke = gate.store.snapshot().seq();
        ms += 10;
        let repeat_revoked = match dev_call_input(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-read-plain-note",
            PLAIN_READ_NOTE,
            frame(&()),
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done with withheld output: {other:?}"),
        };
        assert!(
            repeat_revoked.is_empty(),
            "kept answer over revoked plain row must be withheld, got {repeat_revoked:?}"
        );
        assert_eq!(gate.store.snapshot().seq(), seq_after_revoke);

        // --- Part 2: Multi-reader mismatch via audience.readers (Owner + Bob audience) ---
        let bob_read_2 = give_grant(&mut gate, "give-bob-read-2", bob, &[powers::READ], &mut ms);
        let audience_input = ActInput {
            audience: vec![Audience::Person(bob.0)],
            args: postcard::to_allocvec(&()).expect("unit encodes"),
            ..ActInput::default()
        }
        .encode();
        ms += 10;
        let first_aud = match owner_call_input(
            &mut gate,
            "owner-show-summary-to-bob",
            PLAIN_SHOW_SUMMARY,
            audience_input.clone(),
            None,
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done for show_summary to authorized bob: {other:?}"),
        };
        assert_eq!(first_aud, b"summary-body-for-readers");

        // Authorized repeat succeeds.
        ms += 10;
        let repeat_aud_ok = match owner_call_input(
            &mut gate,
            "owner-show-summary-to-bob",
            PLAIN_SHOW_SUMMARY,
            audience_input.clone(),
            None,
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done on authorized audience repeat: {other:?}"),
        };
        assert_eq!(repeat_aud_ok, first_aud);

        // Revoke Bob's read grant; Owner (readers[0]) can still read, but audience reader Bob cannot.
        take_back(&mut gate, "revoke-bob-read-2", bob_read_2, &mut ms);
        ms += 10;
        let repeat_aud_withheld = match owner_call_input(
            &mut gate,
            "owner-show-summary-to-bob",
            PLAIN_SHOW_SUMMARY,
            audience_input,
            None,
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done with withheld output: {other:?}"),
        };
        assert!(
            repeat_aud_withheld.is_empty(),
            "kept answer must be withheld when an audience reader lacks sight"
        );

        // --- Part 3: Multi-reader mismatch across judged.readers (`Owner` acting `for_whom: Bob`) ---
        let bob_read_3 = give_grant(&mut gate, "give-bob-read-3", bob, &[powers::READ], &mut ms);
        ms += 10;
        let first_for_bob = match owner_call_input(
            &mut gate,
            "owner-for-bob-read-summary",
            PLAIN_READ_SUMMARY,
            frame(&()),
            Some(Holder::person(bob)),
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done for owner acting for authorized bob: {other:?}"),
        };
        assert_eq!(first_for_bob, b"summary-body-for-readers");

        // Authorized repeat succeeds.
        ms += 10;
        let repeat_for_bob_ok = match owner_call_input(
            &mut gate,
            "owner-for-bob-read-summary",
            PLAIN_READ_SUMMARY,
            frame(&()),
            Some(Holder::person(bob)),
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done on authorized multi-holder repeat: {other:?}"),
        };
        assert_eq!(repeat_for_bob_ok, first_for_bob);

        // Revoke Bob's read grant; Owner (readers[0]) can still read, but readers[1] (Bob) cannot.
        take_back(&mut gate, "revoke-bob-read-3", bob_read_3, &mut ms);
        ms += 10;
        let repeat_for_bob_withheld = match owner_call_input(
            &mut gate,
            "owner-for-bob-read-summary",
            PLAIN_READ_SUMMARY,
            frame(&()),
            Some(Holder::person(bob)),
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done with withheld output: {other:?}"),
        };
        assert!(
            repeat_for_bob_withheld.is_empty(),
            "kept answer must be withheld when any reader in judged.readers lacks sight"
        );
    }

    const OUTERPACK: Name = Name::new("outerpack");
    const OUTER_STAMP: Name = Name::new("outerpack.stamp");
    const OUTER_EFFECT: Name = Name::new("outerpack.effect");
    const OUTER_CALL_SUMMARY: Name = Name::new("outerpack.call_summary");
    const OUTER_CALL_NOTE: Name = Name::new("outerpack.call_note");

    fn outerpack_decl() -> Declaration {
        let mut d = Declaration::new(OUTERPACK, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(OUTER_STAMP, OUTER_STAMP, Shape::Table)];
        d.effects = vec![EffectDecl {
            name: OUTER_EFFECT,
            guarded: false,
        }];
        let mk_write = |name: Name| {
            VerbDecl::write(
                name,
                Name::new("outerpack.in"),
                Name::new("outerpack.out"),
                classes::REVERSIBLE_WORK,
                Undo::ByVerb {
                    verb: OUTER_CALL_SUMMARY,
                },
                &[OUTER_EFFECT],
            )
        };
        d.verbs = vec![mk_write(OUTER_CALL_SUMMARY), mk_write(OUTER_CALL_NOTE)];
        d.grant_asked
            .powers
            .extend([PLAIN_READ_SUMMARY, PLAIN_READ_NOTE, powers::READ]);
        d
    }

    struct OuterPackBody;

    impl CompiledBody for OuterPackBody {
        fn pin(&self) -> Pin {
            outerpack_decl().pin()
        }
        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            _view: &dyn View,
            _input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let inner_verb = if *name == OUTER_CALL_SUMMARY {
                PLAIN_READ_SUMMARY
            } else if *name == OUTER_CALL_NOTE {
                PLAIN_READ_NOTE
            } else {
                return Err(Refusal::new(Name::new("outerpack.unknown"), "unknown verb"));
            };
            let output = match core.call_verb(&inner_verb, &frame(&())) {
                core_pack_api::InnerCall::Done(bytes) => bytes,
                other => {
                    return Err(Refusal::new(
                        Name::new("outerpack.inner_failed"),
                        format!("inner call {inner_verb} did not finish with bytes: {other:?}"),
                    ));
                }
            };
            let stamp_key = RowKey::by_id(OUTER_STAMP, cx.act);
            Ok(Answer {
                output,
                batch: Batch::new().put(Draft::new(
                    stamp_key,
                    OUTER_STAMP,
                    cx.place,
                    b"outer-ok".to_vec(),
                )),
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn kept_answer_allows_inner_pack_plain_row_while_enforcing_revocation() {
        let mut ms = 1_000u64;
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![plainpack_decl(), outerpack_decl()],
            bodies: vec![Arc::new(PlainPackBody), Arc::new(OuterPackBody)],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: at(ms),
        })
        .expect("vault opens");
        install_pack(&mut gate, &plainpack_decl(), &mut ms);
        install_pack(&mut gate, &outerpack_decl(), &mut ms);
        owner_done(&mut gate, "seed-plain", PLAIN_SEED, &(), &mut ms);

        let give_outer = Give::new(
            judge::pack_holder(&OUTERPACK),
            None,
            [PLAIN_READ_SUMMARY, PLAIN_READ_NOTE, powers::READ]
                .into_iter()
                .collect(),
            GrantReach::Vault,
            GrantKind::Ordinary,
        );
        owner_done(
            &mut gate,
            "give-outerpack-powers",
            grant_verbs::GIVE,
            &give_outer,
            &mut ms,
        );

        let (bob, bob_keys, bob_key) = invite_person(&mut gate, "Bob", &mut ms);
        let _bob_verbs = give_grant(
            &mut gate,
            "give-bob-outer-and-plain-verbs",
            bob,
            &[
                OUTER_CALL_SUMMARY,
                OUTER_CALL_NOTE,
                PLAIN_READ_SUMMARY,
                PLAIN_READ_NOTE,
            ],
            &mut ms,
        );
        let bob_read = give_grant(&mut gate, "give-bob-read", bob, &[powers::READ], &mut ms);

        // 1. Authorized repeat of outer call whose inner call read PLAIN_SUMMARY (inner pack's
        //    undeclared plain table) returns the kept answer without committing a new write.
        ms += 10;
        let first_owner_summary = match owner_call_input(
            &mut gate,
            "owner-outer-summary",
            OUTER_CALL_SUMMARY,
            frame(&()),
            None,
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done for owner outer summary: {other:?}"),
        };
        assert_eq!(first_owner_summary, b"summary-body-for-readers");
        let summary_measured = read_measurement(
            &gate.store.snapshot(),
            &CallId::of(&[b"owner-outer-summary"]),
        )
        .expect("outer summary measurement recorded");
        assert!(summary_measured.served.contains(&summary_key()));

        let seq_before_owner_repeat = gate.store.snapshot().seq();
        ms += 10;
        let repeat_owner_summary = match owner_call_input(
            &mut gate,
            "owner-outer-summary",
            OUTER_CALL_SUMMARY,
            frame(&()),
            None,
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done on authorized owner outer summary repeat: {other:?}"),
        };
        assert_eq!(repeat_owner_summary, first_owner_summary);
        assert_eq!(gate.store.snapshot().seq(), seq_before_owner_repeat);

        // Bob holding powers::READ also gets the kept answer on repeat of OUTER_CALL_SUMMARY.
        ms += 10;
        let first_bob_summary = match dev_call_input(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-outer-summary",
            OUTER_CALL_SUMMARY,
            frame(&()),
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done for bob outer summary: {other:?}"),
        };
        assert_eq!(first_bob_summary, b"summary-body-for-readers");

        let seq_before_bob_summary_repeat = gate.store.snapshot().seq();
        ms += 10;
        let repeat_bob_summary = match dev_call_input(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-outer-summary",
            OUTER_CALL_SUMMARY,
            frame(&()),
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done on authorized bob outer summary repeat: {other:?}"),
        };
        assert_eq!(repeat_bob_summary, first_bob_summary);
        assert_eq!(gate.store.snapshot().seq(), seq_before_bob_summary_repeat);

        // 2. Authorized repeat of outer call whose inner call read PLAIN_NOTE (AnyoneInThePlace)
        //    returns the kept answer while Bob holds powers::READ, and withholds it once revoked.
        ms += 10;
        let first_bob_note = match dev_call_input(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-outer-note",
            OUTER_CALL_NOTE,
            frame(&()),
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done for bob outer note: {other:?}"),
        };
        assert_eq!(first_bob_note, b"plain-note-secret-payload");
        let note_measured =
            read_measurement(&gate.store.snapshot(), &CallId::of(&[b"bob-outer-note"]))
                .expect("outer note measurement recorded");
        assert!(note_measured.served.contains(&note_key()));

        let seq_before_note_repeat = gate.store.snapshot().seq();
        ms += 10;
        let repeat_bob_note_ok = match dev_call_input(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-outer-note",
            OUTER_CALL_NOTE,
            frame(&()),
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done on authorized bob outer note repeat: {other:?}"),
        };
        assert_eq!(repeat_bob_note_ok, first_bob_note);
        assert_eq!(gate.store.snapshot().seq(), seq_before_note_repeat);

        take_back(&mut gate, "revoke-bob-read", bob_read, &mut ms);
        assert!(
            gate.store.snapshot().get(&note_key()).is_some(),
            "inner plain note row still exists in snapshot"
        );
        let seq_after_revoke = gate.store.snapshot().seq();
        ms += 10;
        let repeat_bob_note_revoked = match dev_call_input(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-outer-note",
            OUTER_CALL_NOTE,
            frame(&()),
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done with withheld output for bob outer note: {other:?}"),
        };
        assert!(
            repeat_bob_note_revoked.is_empty(),
            "kept answer over revoked inner plain note must be withheld, got {repeat_bob_note_revoked:?}"
        );
        assert_eq!(gate.store.snapshot().seq(), seq_after_revoke);

        // Revoking Bob's powers::READ also withholds Bob's outer summary repeat via combined shown.
        ms += 10;
        let repeat_bob_summary_revoked = match dev_call_input(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-outer-summary",
            OUTER_CALL_SUMMARY,
            frame(&()),
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done with withheld output for bob outer summary: {other:?}"),
        };
        assert!(
            repeat_bob_summary_revoked.is_empty(),
            "kept answer over inner plain summary must be withheld when reader lacks sight, got {repeat_bob_summary_revoked:?}"
        );
        assert_eq!(gate.store.snapshot().seq(), seq_after_revoke);

        // 3. Erasing the inner pack's plain row (PLAIN_SUMMARY) withholds the outer act's kept answer.
        ms += 10;
        let actor = Holder::machine(gate.machine);
        let erase_plan = CommitPlan {
            header: ActHeader {
                call: CallId::of(&[b"erase-plain-summary"]),
                verb: Name::new("test.erase_plain_summary"),
                actor,
                for_whom: actor,
                place: vault_place(),
                under: Vec::new(),
                origin: Origin::Host,
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch: Batch::new().delete(summary_key()),
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        };
        commit::commit_at(&mut gate, erase_plan, at(ms)).expect("erase plain summary commit");
        assert!(
            gate.store.snapshot().get(&summary_key()).is_none(),
            "inner plain summary row must be erased"
        );

        let seq_after_erase = gate.store.snapshot().seq();
        ms += 10;
        let repeat_owner_summary_erased = match owner_call_input(
            &mut gate,
            "owner-outer-summary",
            OUTER_CALL_SUMMARY,
            frame(&()),
            None,
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done with withheld output after erase: {other:?}"),
        };
        assert!(
            repeat_owner_summary_erased.is_empty(),
            "kept answer must be withheld after inner plain row is erased, got {repeat_owner_summary_erased:?}"
        );
        assert_eq!(gate.store.snapshot().seq(), seq_after_erase);
    }

    const ROOMPACK: Name = Name::new("roompack");
    const ROOMPACK_STAMP: Name = Name::new("roompack.stamp");
    const ROOMPACK_EFFECT: Name = Name::new("roompack.effect");
    const ROOMPACK_LIST_ROOMS: Name = Name::new("roompack.list_rooms");
    const ROOMCALLER: Name = Name::new("roomcaller");
    const ROOMCALLER_STAMP: Name = Name::new("roomcaller.stamp");
    const ROOMCALLER_EFFECT: Name = Name::new("roomcaller.effect");
    const ROOMCALLER_NOOP: Name = Name::new("roomcaller.noop");

    fn roompack_decl() -> Declaration {
        let mut d = Declaration::new(ROOMPACK, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(ROOMPACK_STAMP, ROOMPACK_STAMP, Shape::Table)];
        d.effects = vec![EffectDecl {
            name: ROOMPACK_EFFECT,
            guarded: false,
        }];
        d.verbs = vec![VerbDecl::write(
            ROOMPACK_LIST_ROOMS,
            Name::new("roompack.in"),
            Name::new("roompack.out"),
            classes::REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: ROOMPACK_LIST_ROOMS,
            },
            &[ROOMPACK_EFFECT],
        )];
        d.grant_asked.powers.insert(powers::READ);
        d
    }

    struct RoomPackBody;

    impl CompiledBody for RoomPackBody {
        fn pin(&self) -> Pin {
            roompack_decl().pin()
        }
        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            _view: &dyn View,
            _input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            use crate::core_body::part_a::scope as scope_verbs;
            if *name != ROOMPACK_LIST_ROOMS {
                return Err(Refusal::new(Name::new("roompack.unknown"), "unknown verb"));
            }
            let output =
                match core.call_verb(&scope_verbs::READ_ROOMS, &frame(&scope_verbs::Nothing)) {
                    core_pack_api::InnerCall::Done(bytes) => bytes,
                    other => {
                        return Err(Refusal::new(
                            Name::new("roompack.inner_failed"),
                            format!("nested scope.read_rooms did not finish with bytes: {other:?}"),
                        ));
                    }
                };
            let stamp_key = RowKey::by_id(ROOMPACK_STAMP, cx.act);
            Ok(Answer {
                output,
                batch: Batch::new().put(Draft::new(
                    stamp_key,
                    ROOMPACK_STAMP,
                    cx.place,
                    b"rooms-ok".to_vec(),
                )),
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    fn roomcaller_decl() -> Declaration {
        let mut d = Declaration::new(ROOMCALLER, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(
            ROOMCALLER_STAMP,
            ROOMCALLER_STAMP,
            Shape::Table,
        )];
        d.effects = vec![EffectDecl {
            name: ROOMCALLER_EFFECT,
            guarded: false,
        }];
        d.verbs = vec![VerbDecl::write(
            ROOMCALLER_NOOP,
            Name::new("roomcaller.in"),
            Name::new("roomcaller.out"),
            classes::REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: ROOMCALLER_NOOP,
            },
            &[ROOMCALLER_EFFECT],
        )];
        d.grant_asked
            .powers
            .extend([ROOMPACK_LIST_ROOMS, powers::READ]);
        d
    }

    struct RoomCallerBody;

    impl CompiledBody for RoomCallerBody {
        fn pin(&self) -> Pin {
            roomcaller_decl().pin()
        }
        fn call(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            Ok(Answer::default())
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    fn give_grant_at(
        gate: &mut Gate,
        label: &str,
        holder: Holder,
        ps: &[Name],
        reach: GrantReach,
        ms: &mut u64,
    ) -> GrantId {
        let before: Vec<GrantId> = gate.folded.grant.all().map(|(g, _)| g.id).collect();
        let give = Give::new(
            holder,
            None,
            ps.iter().cloned().collect(),
            reach,
            GrantKind::Ordinary,
        );
        owner_done(gate, label, grant_verbs::GIVE, &give, ms);
        gate.folded
            .grant
            .all()
            .map(|(g, _)| g.id)
            .find(|id| !before.contains(id))
            .expect("new grant id present")
    }

    fn make_room_at(
        gate: &mut Gate,
        call_label: &str,
        room_place: Place,
        member: Option<PersonId>,
        ms: &mut u64,
    ) -> (Id, RowKey) {
        use crate::core_body::part_a::scope as scope_verbs;
        *ms += 10;
        let mk_input = ActInput {
            place: Some(room_place),
            args: postcard::to_allocvec(&scope_verbs::Nothing).expect("nothing encodes"),
            ..ActInput::default()
        }
        .encode();
        let mk_out = match owner_call_input(
            gate,
            &format!("owner-make-{call_label}"),
            scope_verbs::MAKE_ROOM,
            mk_input,
            None,
            at(*ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done for scope.make_room: {other:?}"),
        };
        let room_id: Id = postcard::from_bytes(&mk_out).expect("room id decodes");
        if let Some(member) = member {
            *ms += 10;
            let add_input = ActInput {
                place: Some(room_place),
                args: postcard::to_allocvec(&scope_verbs::RoomAdd {
                    room: room_id,
                    who: member.0,
                    history: scope_verbs::History::Full,
                    role: None,
                })
                .expect("room add encodes"),
                ..ActInput::default()
            }
            .encode();
            match owner_call_input(
                gate,
                &format!("owner-add-member-{call_label}"),
                scope_verbs::ADD_TO_ROOM,
                add_input,
                None,
                at(*ms),
            ) {
                CallAnswer::Done { .. } => {}
                other => panic!("expected Done for scope.add_to_room: {other:?}"),
            }
        }
        let room_key = RowKey::by_id(core_scope::TABLE_ROOM, room_id);
        assert!(
            gate.store.snapshot().get(&room_key).is_some(),
            "scope.room row must exist in snapshot"
        );
        (room_id, room_key)
    }

    #[test]
    fn kept_answer_allows_nested_core_plain_table_repeat_and_enforces_revocation() {
        use crate::core_body::part_a::scope as scope_verbs;
        use core_rows::scope::Axis;

        let mut ms = 1_000u64;
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![roompack_decl(), roomcaller_decl()],
            bodies: vec![Arc::new(RoomPackBody), Arc::new(RoomCallerBody)],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: at(ms),
        })
        .expect("vault opens");
        install_pack(&mut gate, &roompack_decl(), &mut ms);
        install_pack(&mut gate, &roomcaller_decl(), &mut ms);
        give_grant_at(
            &mut gate,
            "give-roompack-read",
            judge::pack_holder(&ROOMPACK),
            &[powers::READ],
            GrantReach::Vault,
            &mut ms,
        );
        give_grant_at(
            &mut gate,
            "give-roomcaller-powers",
            judge::pack_holder(&ROOMCALLER),
            &[ROOMPACK_LIST_ROOMS, powers::READ],
            GrantReach::Vault,
            &mut ms,
        );

        let owner = gate.folded.people.first_person().expect("owner person");
        let (bob, bob_keys, bob_key) = invite_person(&mut gate, "Bob", &mut ms);
        // Shared room (Bob is a member, so `scope.read_rooms` lists it for Bob) and an Owner-only
        // room (Bob is NOT a member, so Bob's sight over `private_room_place` depends strictly on
        // Bob's `powers::READ` Grant). Both `scope.room` rows are scanned and recorded in served.
        let shared_room_place = Place {
            relationship: Axis::One(test_id("core-plain-shared-room-place")),
            ..vault_place()
        };
        let room_place = Place {
            relationship: Axis::One(test_id("core-plain-room-place")),
            ..vault_place()
        };
        let other_place = Place {
            relationship: Axis::One(test_id("core-plain-other-place")),
            ..vault_place()
        };
        let (room_id, shared_room_key) = make_room_at(
            &mut gate,
            "shared-room",
            shared_room_place,
            Some(bob),
            &mut ms,
        );
        let (_private_room_id, room_key) =
            make_room_at(&mut gate, "private-room", room_place, None, &mut ms);

        let _bob_verbs = give_grant(
            &mut gate,
            "give-bob-roompack-verb",
            bob,
            &[ROOMPACK_LIST_ROOMS],
            &mut ms,
        );
        let bob_read = give_grant(&mut gate, "give-bob-read", bob, &[powers::READ], &mut ms);

        let assert_lists_room = |bytes: &[u8], label: &str| {
            let rooms: Vec<scope_verbs::ScopeRoom> =
                postcard::from_bytes(bytes).unwrap_or_else(|e| {
                    panic!("{label}: expected RoomsSeen bytes, decode failed ({e}): {bytes:?}")
                });
            assert!(
                rooms.iter().any(|r| r.room == room_id),
                "{label}: expected room {room_id:?} in {rooms:?}"
            );
        };

        // 1. Authorized top-level repeat by Owner returns the kept answer without writing.
        ms += 10;
        let first_owner = match owner_call_input(
            &mut gate,
            "owner-roompack-list",
            ROOMPACK_LIST_ROOMS,
            frame(&()),
            None,
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done for owner roompack list: {other:?}"),
        };
        assert_lists_room(&first_owner, "owner first");
        let owner_measured = read_measurement(
            &gate.store.snapshot(),
            &CallId::of(&[b"owner-roompack-list"]),
        )
        .expect("owner measurement recorded");
        assert!(owner_measured.served.contains(&shared_room_key));
        assert!(owner_measured.served.contains(&room_key));

        let seq_before_owner_repeat = gate.store.snapshot().seq();
        ms += 10;
        let repeat_owner = match owner_call_input(
            &mut gate,
            "owner-roompack-list",
            ROOMPACK_LIST_ROOMS,
            frame(&()),
            None,
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done on owner repeat: {other:?}"),
        };
        assert_eq!(repeat_owner, first_owner);
        assert_eq!(gate.store.snapshot().seq(), seq_before_owner_repeat);

        // 2. Authorized top-level repeat by non-Owner holder (Bob) returns the kept answer.
        ms += 10;
        let first_bob = match dev_call_input(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-roompack-list",
            ROOMPACK_LIST_ROOMS,
            frame(&()),
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done for bob roompack list: {other:?}"),
        };
        assert_lists_room(&first_bob, "bob first");
        let bob_measured =
            read_measurement(&gate.store.snapshot(), &CallId::of(&[b"bob-roompack-list"]))
                .expect("bob measurement recorded");
        assert!(bob_measured.served.contains(&room_key));

        let seq_before_bob_repeat = gate.store.snapshot().seq();
        ms += 10;
        let repeat_bob = match dev_call_input(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-roompack-list",
            ROOMPACK_LIST_ROOMS,
            frame(&()),
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done on authorized bob repeat: {other:?}"),
        };
        assert_eq!(repeat_bob, first_bob);
        assert_eq!(gate.store.snapshot().seq(), seq_before_bob_repeat);

        // 3. Authorized nested repeats (`Origin::Nested` via `run_nested` and `kept_fill_now_with`)
        //    for Owner, Bob, and Owner carrying Bob as outer audience return the kept answer.
        let nested_req = |call_name: &str| CallReq {
            call: CallId::of(&[call_name.as_bytes()]),
            verb: ROOMPACK_LIST_ROOMS,
            input: frame(&()),
            presented: Presented::OneMachine,
            for_whom: None,
            place: vault_place(),
        };
        let nested_origin =
            |outer_name: &str, person: PersonId, audience: Vec<Audience>| Origin::Nested {
                outer: CallId::of(&[outer_name.as_bytes()]),
                chain: vec![Holder::person(person), judge::pack_holder(&ROOMCALLER)],
                fills: None,
                in_fill: 0,
                audience,
                bound: Vec::new(),
                read: Vec::new(),
                carried: None,
                ordinal: 0,
            };
        let owner_proof = FirstProof {
            owner_grade: true,
            sign_in_alone: false,
        };

        let owner_nested_req = nested_req("nested-owner-roompack-list");
        let owner_nested_origin = nested_origin("outer-owner-caller", owner, Vec::new());
        ms += 10;
        let (owner_n1, owner_n1_not, owner_n1_read) = run_nested(
            &mut gate,
            owner_nested_req.clone(),
            owner_nested_origin.clone(),
            owner_proof,
            FromOuter::default(),
            at(ms),
        );
        assert!(
            owner_n1_not.is_none(),
            "unexpected not_at_hand: {owner_n1_not:?}"
        );
        let owner_nested_first = match owner_n1 {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done for owner nested call: {other:?}"),
        };
        assert_lists_room(&owner_nested_first, "owner nested first");
        assert!(
            owner_n1_read
                .expect("owner nested inner read")
                .served
                .contains(&room_key)
        );

        let seq_before_nested_owner = gate.store.snapshot().seq();
        ms += 10;
        let (owner_n2, owner_n2_not, owner_n2_read) = run_nested(
            &mut gate,
            owner_nested_req.clone(),
            owner_nested_origin.clone(),
            owner_proof,
            FromOuter::default(),
            at(ms),
        );
        assert!(
            owner_n2_not.is_none(),
            "authorized owner nested repeat must not withhold: {owner_n2_not:?}"
        );
        let owner_nested_repeat = match owner_n2 {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done on owner nested repeat: {other:?}"),
        };
        assert_eq!(owner_nested_repeat, owner_nested_first);
        assert!(
            owner_n2_read
                .expect("owner repeat inner read")
                .served
                .contains(&room_key)
        );
        assert_eq!(gate.store.snapshot().seq(), seq_before_nested_owner);

        ms += 10;
        let (owner_kept_fill, owner_kept_read) = kept_fill_now_with(
            &gate,
            owner_nested_req.clone(),
            owner_nested_origin.clone(),
            owner_proof,
            FromOuter::default(),
            at(ms),
        )
        .expect("authorized owner kept_fill_now_with must return kept answer");
        assert_eq!(owner_kept_fill, owner_nested_first);
        assert!(owner_kept_read.served.contains(&room_key));

        let bob_nested_req = nested_req("nested-bob-roompack-list");
        let bob_nested_origin = nested_origin("outer-bob-caller", bob, Vec::new());
        ms += 10;
        let (bob_n1, bob_n1_not, bob_n1_read) = run_nested(
            &mut gate,
            bob_nested_req.clone(),
            bob_nested_origin.clone(),
            FirstProof::default(),
            FromOuter::default(),
            at(ms),
        );
        assert!(
            bob_n1_not.is_none(),
            "unexpected not_at_hand: {bob_n1_not:?}"
        );
        let bob_nested_first = match bob_n1 {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done for bob nested call: {other:?}"),
        };
        assert_lists_room(&bob_nested_first, "bob nested first");
        assert!(
            bob_n1_read
                .expect("bob nested inner read")
                .served
                .contains(&room_key)
        );

        let seq_before_nested_bob = gate.store.snapshot().seq();
        ms += 10;
        let (bob_n2, bob_n2_not, bob_n2_read) = run_nested(
            &mut gate,
            bob_nested_req.clone(),
            bob_nested_origin.clone(),
            FirstProof::default(),
            FromOuter::default(),
            at(ms),
        );
        assert!(
            bob_n2_not.is_none(),
            "authorized bob nested repeat must not withhold: {bob_n2_not:?}"
        );
        let bob_nested_repeat = match bob_n2 {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done on bob nested repeat: {other:?}"),
        };
        assert_eq!(bob_nested_repeat, bob_nested_first);
        assert!(
            bob_n2_read
                .expect("bob repeat inner read")
                .served
                .contains(&room_key)
        );
        assert_eq!(gate.store.snapshot().seq(), seq_before_nested_bob);

        ms += 10;
        let (bob_kept_fill, bob_kept_read) = kept_fill_now_with(
            &gate,
            bob_nested_req.clone(),
            bob_nested_origin.clone(),
            FirstProof::default(),
            FromOuter::default(),
            at(ms),
        )
        .expect("authorized bob kept_fill_now_with must return kept answer");
        assert_eq!(bob_kept_fill, bob_nested_first);
        assert!(bob_kept_read.served.contains(&room_key));

        let aud_nested_req = nested_req("nested-owner-aud-bob");
        let aud_nested_origin = nested_origin(
            "outer-owner-aud-caller",
            owner,
            vec![Audience::Person(bob.0)],
        );
        ms += 10;
        let (aud_n1, aud_n1_not, _) = run_nested(
            &mut gate,
            aud_nested_req.clone(),
            aud_nested_origin.clone(),
            owner_proof,
            FromOuter::default(),
            at(ms),
        );
        assert!(
            aud_n1_not.is_none(),
            "unexpected not_at_hand: {aud_n1_not:?}"
        );
        let aud_nested_first = match aud_n1 {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done for owner+bob-audience nested call: {other:?}"),
        };
        assert_lists_room(&aud_nested_first, "owner+bob-audience nested first");

        ms += 10;
        let (aud_n2, aud_n2_not, _) = run_nested(
            &mut gate,
            aud_nested_req.clone(),
            aud_nested_origin.clone(),
            owner_proof,
            FromOuter::default(),
            at(ms),
        );
        assert!(
            aud_n2_not.is_none(),
            "authorized audience nested repeat must succeed: {aud_n2_not:?}"
        );
        match aud_n2 {
            CallAnswer::Done { output, .. } => assert_eq!(output, aud_nested_first),
            other => panic!("expected Done on authorized audience nested repeat: {other:?}"),
        }

        // 4. Revoking Bob's read grant covering `room_place` MUST withhold Bob's top-level,
        //    nested, `kept_fill_now_with`, and audience-carrying nested repeats (fail-closed),
        //    even while Bob still holds `ROOMPACK_LIST_ROOMS` (or `powers::READ` at an unrelated place).
        take_back(&mut gate, "revoke-bob-read", bob_read, &mut ms);
        let seq_after_revoke = gate.store.snapshot().seq();

        ms += 10;
        let repeat_bob_revoked = match dev_call_input(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-roompack-list",
            ROOMPACK_LIST_ROOMS,
            frame(&()),
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done with withheld output for revoked bob: {other:?}"),
        };
        assert!(
            repeat_bob_revoked.is_empty(),
            "top-level repeat must be withheld after read grant revocation, got {repeat_bob_revoked:?}"
        );
        assert_eq!(gate.store.snapshot().seq(), seq_after_revoke);

        ms += 10;
        let (bob_n_revoked, bob_n_revoked_not, _) = run_nested(
            &mut gate,
            bob_nested_req.clone(),
            bob_nested_origin.clone(),
            FirstProof::default(),
            FromOuter::default(),
            at(ms),
        );
        assert_eq!(bob_n_revoked_not, Some(AnswerNotAtHand::Withheld));
        match bob_n_revoked {
            CallAnswer::Done { output, .. } => assert!(output.is_empty()),
            other => panic!("expected Done with empty output on revoked nested repeat: {other:?}"),
        }

        ms += 10;
        assert!(matches!(
            kept_fill_now_with(
                &gate,
                bob_nested_req.clone(),
                bob_nested_origin.clone(),
                FirstProof::default(),
                FromOuter::default(),
                at(ms),
            ),
            Err(AnswerNotAtHand::Withheld)
        ));

        ms += 10;
        let (aud_n_revoked, aud_n_revoked_not, _) = run_nested(
            &mut gate,
            aud_nested_req,
            aud_nested_origin,
            owner_proof,
            FromOuter::default(),
            at(ms),
        );
        assert_eq!(aud_n_revoked_not, Some(AnswerNotAtHand::Withheld));
        match aud_n_revoked {
            CallAnswer::Done { output, .. } => assert!(output.is_empty()),
            other => {
                panic!("expected Done with empty output when audience reader lost sight: {other:?}")
            }
        }

        // Giving Bob `powers::READ` only at an unrelated place still withholds repeats over `room_place`.
        let _bob_read_other = give_grant_at(
            &mut gate,
            "give-bob-read-other-place",
            Holder::person(bob),
            &[powers::READ],
            GrantReach::At(other_place),
            &mut ms,
        );
        ms += 10;
        let repeat_bob_wrong_place = match dev_call_input(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-roompack-list",
            ROOMPACK_LIST_ROOMS,
            frame(&()),
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done with withheld output for out-of-scope bob: {other:?}"),
        };
        assert!(repeat_bob_wrong_place.is_empty());

        ms += 10;
        assert!(matches!(
            kept_fill_now_with(
                &gate,
                bob_nested_req,
                bob_nested_origin,
                FirstProof::default(),
                FromOuter::default(),
                at(ms),
            ),
            Err(AnswerNotAtHand::Withheld)
        ));

        // Owner's own top-level and nested repeats remain available.
        ms += 10;
        match owner_call_input(
            &mut gate,
            "owner-roompack-list",
            ROOMPACK_LIST_ROOMS,
            frame(&()),
            None,
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => assert_eq!(output, first_owner),
            other => panic!("expected owner top-level repeat to stay served: {other:?}"),
        }
        ms += 10;
        let (owner_still_ok, _) = kept_fill_now_with(
            &gate,
            owner_nested_req,
            owner_nested_origin,
            owner_proof,
            FromOuter::default(),
            at(ms),
        )
        .expect("owner nested kept_fill_now_with must still succeed");
        assert_eq!(owner_still_ok, owner_nested_first);
    }

    #[test]
    fn kept_answer_rejects_core_plain_row_when_outer_verb_is_core_or_table_mismatched() {
        use crate::core_body::part_a::scope as scope_verbs;
        use core_rows::scope::Axis;

        let mut ms = 1_000u64;
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![roompack_decl()],
            bodies: vec![Arc::new(RoomPackBody)],
            ports: Ports::default(),
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: at(ms),
        })
        .expect("vault opens");
        install_pack(&mut gate, &roompack_decl(), &mut ms);
        give_grant_at(
            &mut gate,
            "give-roompack-read",
            judge::pack_holder(&ROOMPACK),
            &[powers::READ],
            GrantReach::Vault,
            &mut ms,
        );

        let (bob, bob_keys, bob_key) = invite_person(&mut gate, "Bob", &mut ms);
        let room_place = Place {
            relationship: Axis::One(test_id("core-reject-room-place")),
            ..vault_place()
        };
        let other_place = Place {
            relationship: Axis::One(test_id("core-reject-other-place")),
            ..vault_place()
        };
        // Owner-only room so Bob's sight over `room_place` depends strictly on Bob's Grant.
        let (_room_id, room_key) =
            make_room_at(&mut gate, "reject-room", room_place, None, &mut ms);
        let bob_read = give_grant(&mut gate, "give-bob-read", bob, &[powers::READ], &mut ms);

        assert_eq!(
            gate.tables.verbs.owner_of(&scope_verbs::READ_ROOMS),
            Some(&core_pack::CORE)
        );

        // Part 1: Core outer verb (`scope.read_rooms`) recording `scope.room` in Measurement.served.
        // While Bob holds `powers::READ` covering `room_place`, `kept_answer_now` serves the kept answer;
        // when Bob is revoked or only holds `powers::READ` outside `room_place`, `kept_answer_now` withholds it.
        let core_call = CallId::of(&[b"core-read-rooms-bob"]);
        let core_measurement = Measurement {
            call: core_call,
            verb: scope_verbs::READ_ROOMS,
            hooks: Vec::new(),
            served: vec![room_key.clone()],
        };
        ms += 10;
        let actor = Holder::machine(gate.machine);
        let seeded_core = commit::commit_at(
            &mut gate,
            CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"seed-core-measurement"]),
                    verb: scope_verbs::READ_ROOMS,
                    actor,
                    for_whom: actor,
                    place: vault_place(),
                    under: Vec::new(),
                    origin: Origin::Host,
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                batch: Batch::new().put(Draft::new(
                    measurement_key(&core_call),
                    crate::kinds::KIND_MEASUREMENT,
                    vault_place(),
                    postcard::to_allocvec(&core_measurement).expect("measurement encodes"),
                )),
                arrived: Vec::new(),
                acts: Vec::new(),
                clear: Vec::new(),
                keep_answer: None,
            },
            at(ms),
        )
        .expect("seed core measurement");

        let kept_core = KeptCall {
            call: core_call,
            request: test_id("core-read-rooms-req"),
            end: ReceiptEnd::Applied,
            receipt: seeded_core.receipt.id,
            answer: Some(b"core-rooms-kept-answer".to_vec()),
            seq: gate.store.snapshot().seq(),
        };

        let build_bob_core_flight = |gate: &Gate, place: Place, t: Times| -> (ReadState, Flight) {
            let read = gate.read_state(t);
            let message = gate.challenge_for(core_call, t).message();
            let presented = Presented::Key {
                key: bob_keys.public(&bob_key).expect("bob pub"),
                signature: bob_keys
                    .sign(&bob_key, core_people::proof::PURPOSE_CALLER_PROOF, &message)
                    .expect("bob signs"),
            };
            let req = CallReq {
                call: core_call,
                verb: scope_verbs::READ_ROOMS,
                input: frame(&scope_verbs::Nothing),
                presented,
                for_whom: None,
                place,
            };
            let flight = flight_of_with_outer(
                gate,
                &read,
                req,
                Origin::Host,
                FirstProof::default(),
                None,
                FromOuter::default(),
                t,
            )
            .expect("core flight builds");
            (read, flight)
        };

        ms += 10;
        let (read_ok, flight_ok) = build_bob_core_flight(&gate, vault_place(), at(ms));
        let (core_ans, _) = kept_answer_now(&gate, &read_ok, &kept_core, &flight_ok)
            .expect("authorized core verb repeat must return kept answer");
        assert_eq!(core_ans, b"core-rooms-kept-answer");

        // Revoke Bob's read grant -> core verb repeat MUST be withheld.
        take_back(&mut gate, "revoke-bob-read-core", bob_read, &mut ms);
        ms += 10;
        let (read_revoked, flight_revoked) = build_bob_core_flight(&gate, vault_place(), at(ms));
        assert_eq!(
            kept_answer_now(&gate, &read_revoked, &kept_core, &flight_revoked),
            Err(AnswerNotAtHand::Withheld)
        );

        // Give Bob `powers::READ` only at `other_place` (outside `room_place`): `judge_flight` succeeds
        // at `other_place`, and `kept_answer_now` STILL withholds the recorded `scope.room` row.
        let _bob_read_other = give_grant_at(
            &mut gate,
            "give-bob-read-other-core",
            Holder::person(bob),
            &[powers::READ],
            GrantReach::At(other_place),
            &mut ms,
        );
        ms += 10;
        let (read_other, flight_other) = build_bob_core_flight(&gate, other_place, at(ms));
        assert_eq!(
            kept_answer_now(&gate, &read_other, &kept_core, &flight_other),
            Err(AnswerNotAtHand::Withheld)
        );

        // Part 2: Non-core pack verb recording a core kind (`KIND_ROOM_ROSTER`) standing in a
        // mismatched table (`decl.table != key.table`) MUST be withheld even for the Owner.
        ms += 10;
        let first_owner = match owner_call_input(
            &mut gate,
            "owner-roompack-mismatch",
            ROOMPACK_LIST_ROOMS,
            frame(&()),
            None,
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done for owner roompack call: {other:?}"),
        };
        assert!(!first_owner.is_empty());

        ms += 10;
        match owner_call_input(
            &mut gate,
            "owner-roompack-mismatch",
            ROOMPACK_LIST_ROOMS,
            frame(&()),
            None,
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => assert_eq!(output, first_owner),
            other => panic!("expected kept answer before mismatch injection: {other:?}"),
        }

        let spoofed_key = RowKey::by_id(Name::new("scope.wrong_table"), test_id("spoofed-room"));
        let room_body = gate
            .store
            .snapshot()
            .get(&room_key)
            .expect("room row exists")
            .body;
        let owner_call_id = CallId::of(&[b"owner-roompack-mismatch"]);
        let mismatched_measurement = Measurement {
            call: owner_call_id,
            verb: ROOMPACK_LIST_ROOMS,
            hooks: Vec::new(),
            served: vec![room_key.clone(), spoofed_key.clone()],
        };
        ms += 10;
        commit::commit_at(
            &mut gate,
            CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"seed-mismatched-core-table"]),
                    verb: Name::new("test.seed_mismatched_core_table"),
                    actor,
                    for_whom: actor,
                    place: vault_place(),
                    under: Vec::new(),
                    origin: Origin::Host,
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                batch: Batch::new()
                    .put(Draft::new(
                        spoofed_key.clone(),
                        core_scope::KIND_ROOM_ROSTER,
                        vault_place(),
                        room_body,
                    ))
                    .put(Draft::new(
                        measurement_key(&owner_call_id),
                        crate::kinds::KIND_MEASUREMENT,
                        vault_place(),
                        postcard::to_allocvec(&mismatched_measurement)
                            .expect("mismatched measurement encodes"),
                    )),
                arrived: Vec::new(),
                acts: Vec::new(),
                clear: Vec::new(),
                keep_answer: None,
            },
            at(ms),
        )
        .expect("seed mismatched core table row");

        assert!(gate.store.snapshot().get(&spoofed_key).is_some());
        assert_eq!(
            gate.tables.kinds.owner_of(&core_scope::KIND_ROOM_ROSTER),
            Some(&core_pack::CORE)
        );
        assert_ne!(
            gate.tables
                .kinds
                .get(&core_scope::KIND_ROOM_ROSTER)
                .expect("room kind declared")
                .table,
            spoofed_key.table
        );

        let seq_after_mismatch = gate.store.snapshot().seq();
        ms += 10;
        let repeat_mismatched = match owner_call_input(
            &mut gate,
            "owner-roompack-mismatch",
            ROOMPACK_LIST_ROOMS,
            frame(&()),
            None,
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => output,
            other => panic!("expected Done with withheld output on mismatched table: {other:?}"),
        };
        assert!(
            repeat_mismatched.is_empty(),
            "core kind standing in mismatched table must be withheld even for Owner, got {repeat_mismatched:?}"
        );
        assert_eq!(gate.store.snapshot().seq(), seq_after_mismatch);
    }

    struct DummyPort;

    impl OutsidePort for DummyPort {
        fn send(&self, _act: Id, _request: &[u8]) -> SendOutcome {
            SendOutcome::Sent {
                answer: core_pack_api::FarAnswer {
                    status: 200,
                    body: b"ok".to_vec(),
                    ..Default::default()
                }
                .encode(),
            }
        }
        fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
            LookUp::CannotTell
        }
    }

    fn outpack_decl() -> Declaration {
        let mut d = Declaration::new(OUTPACK, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: OUTPACK_SENT,
            guarded: false,
        }];
        let send_verb = VerbDecl::write(
            OUTPACK_SEND,
            Name::new("outpack.in"),
            Name::new("outpack.out"),
            classes::OUTBOUND_SEND,
            Undo::OneWay,
            &[OUTPACK_SENT],
        )
        .calling(OUTPACK_PORT, OUTPACK_OP);
        d.verbs = vec![send_verb];
        let op = PortOperation::new(
            OUTPACK_OP,
            PortReach::EffectOutside,
            Name::new("outpack.req"),
            Name::new("outpack.res"),
        );
        d.ports_offered = vec![
            PortDecl::new(
                OUTPACK_PORT,
                Name::new("outpack.req"),
                Name::new("outpack.res"),
            )
            .with(op),
        ];
        d.requests.shapes = vec![core_decls::secret::RequestShape {
            host: "hook.example".into(),
            method: "POST".into(),
            path: "/deliver".into(),
            class: core_decls::secret::RequestClass::Send,
        }];
        d
    }

    struct OutPackBody;

    impl CompiledBody for OutPackBody {
        fn pin(&self) -> Pin {
            outpack_decl().pin()
        }
        fn call(
            &self,
            name: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if *name != OUTPACK_SEND {
                return Err(Refusal::new(Name::new("outpack.unknown"), "unknown verb"));
            }
            let frame_in: ActInput = postcard::from_bytes(input)
                .map_err(|_| Refusal::new(Name::new("outpack.bad"), "bad frame"))?;
            let payload: String = postcard::from_bytes(&frame_in.args)
                .map_err(|_| Refusal::new(Name::new("outpack.bad"), "bad payload"))?;
            let req = RequestFrame {
                host: "hook.example".into(),
                method: "POST".into(),
                path: "/deliver".into(),
                body: payload.into_bytes(),
                ..RequestFrame::default()
            };
            let _ = core
                .call_port(
                    &PortCall::new(OUTPACK_PORT, OUTPACK_OP),
                    &req.encode(),
                    None,
                )
                .journalled()?;
            Ok(Answer {
                output: b"queued".to_vec(),
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    fn import_pack_decl() -> Declaration {
        let mut d = Declaration::new(IMPORT_PACK, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: IMPORT_EFFECT,
            guarded: false,
        }];
        d.verbs = vec![VerbDecl::write(
            IMPORT_SESSION,
            Name::new("import.asked"),
            Name::new("import.done"),
            classes::OUTBOUND_SEND,
            Undo::OneWay,
            &[IMPORT_EFFECT],
        )];
        d
    }

    struct ImportPackBody;

    impl CompiledBody for ImportPackBody {
        fn pin(&self) -> Pin {
            import_pack_decl().pin()
        }
        fn call(
            &self,
            _name: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _input: &[u8],
            _core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            Ok(Answer {
                output: b"imported".to_vec(),
                ..Answer::default()
            })
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn put_scan_catches_outside_requests_renewed_paid_keeps_and_bad_session_args() {
        let mut ms = 1_000u64;
        let mut ports = Ports::default();
        ports.outside.insert(OUTPACK_PORT, Arc::new(DummyPort));
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: Keystore::in_memory(),
            compiled: vec![outpack_decl(), import_pack_decl()],
            bodies: vec![Arc::new(OutPackBody), Arc::new(ImportPackBody)],
            ports,
            start: Start::OwnersKey,
            first_person: "Ann".into(),
            times: at(ms),
        })
        .expect("vault opens");
        let owner = gate.folded.people.first_person().expect("owner");
        install_pack(&mut gate, &outpack_decl(), &mut ms);
        install_pack(&mut gate, &import_pack_decl(), &mut ms);

        // --- Part 1: `first_secret_pattern_of_put` catches secrets in `&out.outside` ---
        let tag = 'Q';
        let secret_val = format!("Sec{tag}8192{tag}val");
        let secret_query = format!("page=1&api_key={secret_val}&ok=1");
        let bad_req = OutsideRequest::new(OUTPACK_PORT, secret_query.as_bytes().to_vec());
        let hit =
            first_secret_pattern_of_put(None, &Batch::new(), &[], &[], &[bad_req], None, None);
        let (pattern, desc) = hit.expect("outside request secret must be detected");
        assert_eq!(pattern, core_secret::scan::SENSITIVE_ASSIGNMENT);
        assert!(
            desc.contains("outside request 0"),
            "put description should name outside request: {desc}"
        );

        let handle_text = format!("token=[secret:{}]", "ab".repeat(2) + &"12".repeat(3) + "ab");
        let clean_req = OutsideRequest::new(OUTPACK_PORT, handle_text.as_bytes().to_vec());
        assert!(
            first_secret_pattern_of_put(None, &Batch::new(), &[], &[], &[clean_req], None, None)
                .is_none(),
            "clean outside request carrying handle text must pass scan"
        );

        // End-to-end Gate::call on pack outside request: secret refused, clean succeeds.
        ms += 10;
        let bad_call = CallId::of(&[b"outpack-secret"]);
        match owner_call_input(
            &mut gate,
            "outpack-secret",
            OUTPACK_SEND,
            frame(&secret_query),
            None,
            at(ms),
        ) {
            CallAnswer::Refused { refusal, .. } => {
                assert_eq!(
                    refusal.word,
                    core_secret::words::CONTENT_HOLDS_A_SECRET,
                    "outside request holding secret must be refused: {refusal:?}"
                );
            }
            other => panic!("expected Refused for secret outside request, got {other:?}"),
        }
        assert!(
            crate::effect::rows::read_intent(
                &gate.store.snapshot(),
                &crate::effect::IntentKey {
                    call: bad_call,
                    number: 0,
                },
            )
            .expect("reads")
            .is_none(),
            "refused outside request must not be journalled"
        );

        ms += 10;
        match owner_call_input(
            &mut gate,
            "outpack-clean",
            OUTPACK_SEND,
            frame(&handle_text),
            None,
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => assert_eq!(output, b"queued"),
            other => panic!("clean outside request must succeed, got {other:?}"),
        }

        // --- Part 2: `Paid::keeps` blocks renewed short-lived secrets in kept answers ---
        let renewed_value = b"opaque-renewed-short-lived-9f8e7d6c";
        gate.renewed.keep(
            (test_id("renewed-login"), 1),
            renewed_value,
            Some(Moment(500_000)),
        );
        let output_with_renewed = format!(
            "fetched payload: {}",
            std::str::from_utf8(renewed_value).unwrap()
        )
        .into_bytes();
        assert!(
            core_secret::scan::first_pattern_in_stored(&output_with_renewed, None).is_none(),
            "opaque renewed token is not matched by static pattern scan alone"
        );
        let paid_read = paid::Paid {
            read: true,
            cost: None,
        };
        let mut kept_verb = VerbDecl::write(
            Name::new("paid.fetch"),
            Name::new("paid.in"),
            Name::new("paid.out"),
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[],
        );
        assert!(
            !paid_read.keeps(&kept_verb, &output_with_renewed, None, &gate),
            "Paid::keeps must refuse to keep an answer containing a renewed short-lived secret"
        );
        assert!(
            paid_read.keeps(&kept_verb, b"fetched payload: sunny 22C", None, &gate),
            "Paid::keeps must still keep a clean paid-read answer"
        );
        let unpaid = paid::Paid {
            read: false,
            cost: None,
        };
        assert!(unpaid.keeps(&kept_verb, b"clean", None, &gate));
        kept_verb.answer_not_kept = true;
        assert!(!unpaid.keeps(&kept_verb, b"clean", None, &gate));

        // --- Part 3: malformed `import.session` args fail closed with VALUE_NEVER_HELD ---
        let (bob, bob_keys, bob_key) = invite_person(&mut gate, "BobImport", &mut ms);
        let _bob_import = give_grant(
            &mut gate,
            "give-bob-import-session",
            bob,
            &[IMPORT_SESSION],
            &mut ms,
        );
        let about = Subject::Class(classes::OUTBOUND_SEND);
        let author = Author::PolicyHolder(owner);
        let always_ask = ModeRow {
            id: mode_row_id(&about, &GrantReach::Vault, &Whom::Person(bob), &author),
            about,
            at: GrantReach::Vault,
            whom: Whom::Person(bob),
            mode: Mode::AlwaysAsk,
            author,
        };
        owner_done(
            &mut gate,
            "bob-import-always-ask",
            checkin_verbs::WRITE_MODE_ROW,
            &checkin_verbs::ModeChange::Put(always_ask),
            &mut ms,
        );

        // Malformed postcard args for `import.session` must fail closed with VALUE_NEVER_HELD.
        let malformed_input = ActInput {
            args: b"\xff\xff\xffnot-valid-session-asked".to_vec(),
            ..ActInput::default()
        }
        .encode();
        ms += 10;
        match dev_call_input(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-import-malformed",
            IMPORT_SESSION,
            malformed_input,
            at(ms),
        ) {
            CallAnswer::Refused { refusal, .. } => {
                assert_eq!(
                    refusal.word,
                    words::VALUE_NEVER_HELD,
                    "malformed import.session args must fail closed with VALUE_NEVER_HELD: {refusal:?}"
                );
            }
            other => panic!("expected Refused(VALUE_NEVER_HELD) for malformed args, got {other:?}"),
        }

        // Valid `SessionAsked` carrying a secret pattern is also refused with VALUE_NEVER_HELD.
        let secret_session_input = ActInput {
            args: session_evidence::encode_session_asked_for_test(secret_query.as_bytes().to_vec()),
            ..ActInput::default()
        }
        .encode();
        ms += 10;
        match dev_call_input(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-import-secret",
            IMPORT_SESSION,
            secret_session_input,
            at(ms),
        ) {
            CallAnswer::Refused { refusal, .. } => {
                assert_eq!(refusal.word, words::VALUE_NEVER_HELD);
            }
            other => panic!("expected Refused(VALUE_NEVER_HELD) for secret args, got {other:?}"),
        }

        // Legitimate clean `SessionAsked` is permitted to be held by Check-in.
        let clean_session_input = ActInput {
            args: session_evidence::encode_session_asked_for_test(
                b"ordinary clean session transcript".to_vec(),
            ),
            ..ActInput::default()
        }
        .encode();
        ms += 10;
        match dev_call_input(
            &mut gate,
            &bob_keys,
            &bob_key,
            "bob-import-clean",
            IMPORT_SESSION,
            clean_session_input,
            at(ms),
        ) {
            CallAnswer::Held { .. } => {}
            other => panic!("clean import.session under AlwaysAsk must be Held, got {other:?}"),
        }
    }
}
