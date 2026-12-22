macro_rules! methods {
    () => {
    /// Need G4 (the ruling on the second reading of audit M33): why an enqueue of the calling pack's OWN kind of
    /// work `kind` under `key` ([`Answer::enqueuing`]) would make NOTHING on this machine now, where that work stands
    /// failed and is not asked again. `Some(run.not_safe_to_repeat)`: a try of it landed and asked for a next one
    /// that its kind, not taken again, does not allow; so on every machine. `Some(run.not_the_executor)`: its entry
    /// was refused for good on another machine, and only that machine asks it again. `None`: nothing of that stands
    /// in the way (the enqueue makes the work or asks it again, or the work is queued, running or over).
    /// A value, never a refusal: the act is not refused for it, and the body says it in its own answer.
    /// It can NOT tell anything of work of a kind another pack declared (the work is looked for under the calling
    /// pack's own name), nor the work's bytes, its tries or who enqueued it.
    fn work_not_asked_again(&self, _kind: &Name, _key: &[u8]) -> Option<Name> {
        None
    }
    /// Need CRIT-RUN-ACTOR of the fan-out: the run this act belongs to, when it is a try of a piece of work of the
    /// pack's own kind ([`crate::WorkDecl`]), or a call a body of that pack made inside such a try of a verb of the
    /// SAME pack (a verb or filler of another pack, and every act inside it, is told `None`): the work's kind and
    /// key, and the proved actor of the act that enqueued it (a person, a machine, or the pack in an act of its own). `None`
    /// for every other act, and for an act a body called that was held and runs later on its own.
    /// It can NOT tell the work's bytes, its tries, another pack's work, or the act's own actor (that is
    /// `ActContext::actor`: in a try, the pack itself); it gives no power: every act of the run is judged under the
    /// pack's own Grant. The default body says `None`.
    fn run_of_act(&self) -> Option<ActRun> {
        None
    }
    };
}
pub(super) use methods;
