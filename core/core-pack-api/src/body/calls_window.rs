macro_rules! methods {
    () => {
    /// Calls a declared verb under a Gate-checked model-window plan and wait mode, returning the
    /// answer alongside the ordered leave report and optional local selection handle, or a typed
    /// no-send / immediate-unavailable / unavailable result. Absent support fails closed and never
    /// delegates to [`CoreCalls::call_verb`].
    fn call_window<'p>(
        &'p self,
        verb: &Name,
        input: &[u8],
        plan: &'p Plan,
        mode: WaitMode,
    ) -> Window<'p, InnerCall> {
        let _ = (verb, input, plan, mode);
        Window::Unavailable
    }
    /// Calls a port operation under a Gate-checked model-window plan and wait mode: the port
    /// counterpart of [`CoreCalls::call_window`]. Absent support fails closed and never delegates
    /// to [`CoreCalls::call_port`].
    fn fill_window<'p>(
        &'p self,
        call: &PortCall,
        request: &[u8],
        bound: Option<&BoundEnvelope>,
        plan: &'p Plan,
        mode: WaitMode,
    ) -> Window<'p, PortAnswer> {
        let _ = (call, request, bound, plan, mode);
        Window::Unavailable
    }
    /// Previews the leave report of a model-window plan against the current snapshot without
    /// binding, writing, sending, or side effects. Absent support returns `None`.
    fn preview_window(&self, verb: &Name, input: &[u8], plan: &Plan) -> Option<Report> {
        let _ = (verb, input, plan);
        None
    }
    };
}
pub(super) use methods;
