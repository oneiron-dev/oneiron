macro_rules! methods {
    () => {

    /// Calls a declared verb (of another pack, or of the core) through the Gate.
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall;
    /// The same nested call, naming its slot rather than relying on the order of earlier calls.
    /// The Gate scopes the key to this outer act and request. It is never a caller-chosen Gate id.
    fn call_verb_keyed(&self, verb: &Name, input: &[u8], _key: Id) -> InnerCall {
        self.call_verb(verb, input)
    }
    /// Runs one act of the caller's program under the holders the Gate judged for this act,
    /// without adding this pack or passing on owner grade. Each call has its own receipt and
    /// may be held. Direct-only verbs cannot be called this way.
    fn call_as_caller(&self, verb: &Name, input: &[u8]) -> InnerCall {
        let _ = (verb, input);
        InnerCall::Refused(Refusal::new(
            words::NOT_CALLER_PROGRAM_VERB,
            "this act does not run a caller's program",
        ))
    }
    /// Runs the program pinned at arming time for a firing of a job declared
    /// `runs_armers_program`, as the armer, through the code-mode door with nobody present. The
    /// Gate supplies the armer (`[Holder::person(armer)]`, no owner grade, no pack in the chain)
    /// and the pinned program row strictly from the due row in flight. Every other call of the
    /// pack's body stays under the pack's own Grant alone.
    fn run_armers_program(&self, call: &crate::ArmersProgramCall) -> InnerCall {
        let _ = call;
        InnerCall::Refused(Refusal::new(
            words::NOT_ARMERS_PROGRAM_JOB,
            "this act is not a firing of a job declared to run its armer's program",
        ))
    }
    /// The moment the current scheduled firing started (`DueRow::started_at`), constant across any
    /// `run_again` of the same firing after a held inner act; `None` outside a firing.
    fn firing_started_at(&self) -> Option<Moment> {
        None
    }
    /// Needs BOOK-N3 and MR-12 of the fan-out: the outcome of the inner act of `verb` with `input` that THIS act
    /// started before (in an earlier run, before a hold), as [`CoreCalls::call_verb`] would answer it when the act runs
    /// again: done with its answer, held, done with its answer not at hand, or refused. `None`: this act started no
    /// such inner act that stands. It is the act the NEXT `call_verb` of `verb` with `input` in this run would find, so
    /// a body asks it BEFORE it does its reads again. It STARTS NOTHING and takes no number: the next `call_verb`
    /// finds the same inner act. An answer made from rows is handed only as `call_verb` hands it on a run again (the
    /// inner act this act waited on, in this run); else it is `DoneNotAtHand(Withheld)`.
    /// It can NOT tell of an inner act another act started, nor run a verb or open an ask. The default body refuses
    /// (`pack.no_inner_outcome`): a stand-in of a test hands its own.
    fn inner_outcome(&self, verb: &Name, input: &[u8]) -> Option<InnerCall> {
        let _ = (verb, input);
        Some(InnerCall::Refused(Refusal::new(
            words::NO_INNER_OUTCOME,
            "this core keeps no outcome of an inner call for this body",
        )))
    }
    /// When this body executes a resumed held inner act whose durable `gate.waiting` row still
    /// stands in the Gate for the same pack, verifies that `(cx, verb, args)` matches the exact
    /// resumed inner act (act id, actor, `for_whom`, place, verb, and arguments), consumes that
    /// one-shot match for this body run, and returns the waiting outer act's verb name. Returns
    /// `None` for any non-resumed call, any mismatched context/verb/arguments, any second call in
    /// the same body run, and by default.
    fn take_waiting_outer_verb(&self, cx: &ActContext, verb: &Name, args: &[u8]) -> Option<Name> {
        let _ = (cx, verb, args);
        None
    }
    /// For a resumed held inner act whose durable `gate.waiting` row matched
    /// [`CoreCalls::take_waiting_outer_verb`], reports whether `key` is readable (live or
    /// archived) as a Memory record through the waiting outer act's live narrowed view. Returns
    /// `false` by default and before a waiting outer act matches; exposes no row bytes.
    fn waiting_outer_reads_record(&self, key: &RowKey) -> bool {
        let _ = key;
        false
    }
    };
}
pub(super) use methods;
