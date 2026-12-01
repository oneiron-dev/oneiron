# Requests to the core from the tasks pack

`id | the signature or behaviour needed | why, in ten words | which sentence it blocks`

TASK-DOC | `MemoryCalls::read_document(&self, view: &dyn View, entity: EntityId) -> Option<String>` | a body writes an entity's document and cannot read it | none of the gate; "earlier briefs by revision" is not done
TASK-DEL | Memory's delete and erase of an entity take the caller's pick for the rows of the same kind that name it as their parent (`cascade`: they and what hangs on them go with it; `promote`: their parent becomes its parent), the parent's field declared by the kind | a deleted task's children keep a parent that is gone | sentence 6, the children
TASK-RESTORE | a helper of the proofs' host set-up that archives a whole vault and opens a fresh folder from the archive (the core has the export and the bring-in; no test set-up reaches them) | sentence 9 cannot be walked from a pack's tests | sentence 9
TASK-ROSTER | `CoreCalls::project_seats(&self, place: &Place) -> Result<ProjectSeats, Refusal>` with `ProjectSeats { lead: Option<Id>, roster: Vec<Id>, companion_of: BTreeMap<Id, Id> }`, cut to what the act's reader is shown | a body cannot read who is on a project | none of the nine as written; it blocks "only someone on the roster is named or holds" (design 4.3, TASK-I4), the lead's moves (S3-Q2 A) and the partner (TASK-I11)
TASK-PARK | an answer of a body that parks the caller's run on rows (`Answer::parking_on(&[RowKey])`), woken once when one of them is written | `tasks.wait` records the block and parks no run | none of the nine
TASK-OWN-ENTITY | the core's own verbs that put an entity refuse a kind a pack declared, so that only the pack's body writes a row of it and no caller picks its id (intent of the open pull request 8837) | not walked: no test of this pack calls the core's put for `tasks.task` | none of the nine as written; the brief's section 5 names it for the second half
TASK-MACHINE | `ActContext::machine: Id`, the machine the act runs on | the Accepted fact names no machine today | none
TASK-VAULT-KIND | `ActContext::vault_kind: VaultKind` (`Work` or `Personal`), or `CoreCalls::vault_kind(&self) -> VaultKind` | the refusal dial's default is by the kind of vault | none of the nine; with no level set the dial reads as a work vault's (voice), so a personal vault's bond never defaults to veto
