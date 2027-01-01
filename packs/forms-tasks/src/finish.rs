/// `tasks.finish`: the result of the caller's open try.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FinishArgs {
    pub task: Id,
    /// The try the caller holds, as `tasks.accept` answered it; `None`: the caller's open try.
    pub attempt: Option<Id>,
    pub result: String,
    /// The ask or the review that stood behind this settlement, when one did.
    pub behind: Option<Id>,
    pub judged: Option<Judged>,
}
