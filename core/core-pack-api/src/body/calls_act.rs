macro_rules! methods {
    () => {
    /// Needs HEALTH-RANDOM and ESIGN-LINK of the fan-out: the NEXT 32 random bytes of this act (a link's token, the
    /// draw of a sample). The Gate draws them for the act and keeps them with it: a run again of the same act after
    /// an inner act it waited on was decided (also across a close and reopen) is handed the same bytes in the same
    /// order, so a request made from them reads the same each time; another act, and another pack's body inside this
    /// act, draws others; a call made again after the act ended refused draws anew. No caller can choose or foresee
    /// them.
    /// It can NOT reach: a clock, a host's own source of random numbers, or the bytes another act or pack drew.
    /// The default body refuses (`pack.no_act_random`): a stand-in of a test hands its own.
    fn act_random(&self) -> Result<[u8; 32], Refusal> {
        Err(Refusal::new(
            words::NO_ACT_RANDOM,
            "this core draws no random bytes for an act",
        ))
    }
    /// Need RANK-N2 of the fan-out: the microseconds this run of the act's body has taken so far, as the Gate
    /// measures them on the host's steady clock (a clock that never goes back) from the moment it handed the body
    /// its act, rounded DOWN TO WHOLE MILLISECONDS (always a multiple of 1,000). A body measures its own deadline
    /// against it (a Setting of its pack, or a deadline its caller named in the input): the Gate sets no deadline of
    /// its own on a body, and the act's moment is `ActContext::at`.
    /// It can NOT reach any other clock, tell the time of day, or time one read or inner call finer than a
    /// millisecond. Refused (`pack.no_act_time`) where the host
    /// filled no steady clock, and by the default body.
    fn act_spent_micros(&self) -> Result<u64, Refusal> {
        Err(Refusal::new(
            words::NO_ACT_TIME,
            "this core measures no time of an act",
        ))
    }
    /// The other half of need RANK-N2: from here on, once the act has spent `deadline_ms` (the milliseconds of
    /// [`CoreCalls::act_spent_micros`]), a search, a walk or a list this body asks of Memory stops where it is and
    /// answers with what it found by then, never with a refusal, and the act's receipt says `partial`. The act's frame
    /// may carry a deadline too ([`ActInput::deadline_ms`]): the sooner of the two holds. The answer is the deadline the
    /// reads are now held to; `None`, and nothing is stopped, where there is neither, where the host filled no steady
    /// clock, and by the default body. A body that never asks this reads whole whatever its frame says, so ask it only
    /// where a part of the rows is an answer. It can NOT stop a read of one row by its key, a read through the view, an
    /// inner act or an answer from outside.
    fn reads_end_by(&self, _deadline_ms: Option<u64>) -> Option<u64> {
        None
    }
    /// Write-only step-profile span for a code-guest phase. Returns an inactive guard and reads no
    /// clock whenever the host's step profile is off; exposes no timing information to the body.
    fn guest_span(&self, _phase: core_rows::time::GuestPhase) -> core_rows::time::GuestSpan {
        core_rows::time::GuestSpan::off()
    }
    };
}
pub(super) use methods;
