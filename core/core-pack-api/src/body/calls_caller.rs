macro_rules! methods {
    () => {
    /// True when the call this body runs for was made by ANOTHER BODY while it ran (a nested call of the verb, or
    /// a fill), with an input that body chose; false when it came through the Gate's door or from the core's own
    /// tick. The proved actor of a nested call is the chain's first holder, so an "Owner only" verb asks both:
    /// `cx.actor_is_owner(&core.owners()?) && !core.called_by_a_body()`.
    /// It can NOT tell which pack called, or anything of the acts further out. The default body says false.
    fn called_by_a_body(&self) -> bool {
        false
    }
    /// Need TASKS-CALLER-PACK of the fan-out: the pack whose BODY made the call this body runs for (a nested call of
    /// the verb, or a fill), as the Gate proved it; `None` when no body called ([`CoreCalls::called_by_a_body`] is
    /// false). An offerer lets ONE named pack make a move no other caller may by asking this.
    /// It can NOT tell the packs further out, the first holder of the chain (that is `ActContext::actor`), the
    /// calling body's verb, or what that body read. The default body says `None`.
    fn calling_pack(&self) -> Option<Name> {
        None
    }
    };
}
pub(super) use methods;
