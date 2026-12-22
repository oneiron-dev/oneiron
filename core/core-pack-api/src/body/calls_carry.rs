macro_rules! methods {
    () => {
    /// Need G34: the carry session this act is a step of, when the act is a step of a bridge's run whose session the
    /// Gate opened for the proved person who started it (`Declaration::carries`), and the session lives. `None`: no
    /// session, or it ended. The default body says `None`.
    /// It can NOT tell who the caller is, what the session binds, or open one.
    fn carry_session(&self) -> Option<crate::CarrySessionId> {
        None
    }
    /// Need G34: forwards a call of `verb` for the person the act's carry session binds, as that person's own
    /// direct call: judged on their power, holds, asks and payer line, at a place inside the session's place, its
    /// receipt naming them as actor and the carriage (bridge, pin, session, step). `narrowing` can only narrow the
    /// session ([`crate::Narrowing`]). The body names no session and no caller: the Gate takes both from the act it
    /// runs. Refused, among others: outside a live session (`gate.not_a_carry_entry`, `gate.carry_session_ended`), a
    /// verb outside the targets (`gate.carry_not_this_target`), a place outside (`gate.carry_outside_place`), a
    /// direct-only verb (`gate.direct_only`). The default body refuses `gate.not_a_carry_entry`.
    /// It can NOT: use any power of the bridge's, reach a direct-only verb at any depth, carry owner grade, or
    /// widen what the caller's direct call could do.
    fn forward(&self, verb: &Name, input: &[u8], narrowing: &crate::Narrowing) -> InnerCall {
        let _ = (verb, input, narrowing);
        InnerCall::Refused(Refusal::new(
            words::NOT_A_CARRY_ENTRY,
            "this act is no step of a carry session",
        ))
    }
    };
}
pub(super) use methods;
