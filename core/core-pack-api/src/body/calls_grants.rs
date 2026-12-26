macro_rules! methods {
    () => {
    /// Require this act's local batch to stand on exactly these Grant ids, in order, at
    /// entry, at any earlier hold and at the write. An empty slice requires no Grant ids.
    /// This is an extra precondition, not a power check or leave to write. It does not
    /// cover separate acts this body calls.
    fn expect_grants(&self, expected: &[Id]) -> Result<(), Refusal> {
        let _ = expected;
        Err(Refusal::new(
            Name::new("gate.power_ended"),
            "this core cannot bind a batch to its Grants",
        ))
    }
    /// The ids of the vault's Owners who are in, in id order, as the Gate read them for this act (the packs' needs
    /// CRIT-OWNER, HEALTH-OWNER-ID, SPKR-N1, VIEWS-N6): the people an ask to the Owner goes to, and the list a
    /// body holds an id against ([`ActContext::actor_is_owner`] does that for the proved actor). `Ok` of an empty
    /// list: no Owner is in. `Err` (`pack.owners_not_told`): this core tells of none (the default body, a
    /// stand-in of a test), which is not "no Owner".
    /// It can NOT tell: the role, the Grants or the kind (human or agent) of anyone, an Owner included; who else is
    /// in the vault; an Owner's name, key or account; how any act was proved. It gives no power: an ask, and
    /// every act of the Owner's, is still judged by the Gate. A hook is handed no core and cannot ask.
    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        Err(Refusal::new(
            words::OWNERS_NOT_TOLD,
            "this core tells of no Owners",
        ))
    }
    /// Checks whether `person` is active in the vault and currently holds `power` (a power of a
    /// verb declared by the calling pack) at this act's judged place (`false` for any other
    /// pack's power, any inactive person, or when no standing Grant or Owner role admits it).
    fn person_has_own_power(&self, person: Id, power: &Name) -> bool {
        let _ = (person, power);
        false
    }
    /// The Gate's single chosen Grant basis for this act (`Owner`, `Role`, `Explicit`,
    /// `LegacyOpening`, `Once`, or `None`). Read-only fact for records and masks: never runs a
    /// second authority decision and never returns `SettingOpen`.
    fn grant_basis(&self) -> core_decls::grant::GrantBasis {
        core_decls::grant::GrantBasis::None
    }
    /// When this act resumed because its Check-in ask was answered, the person ids who answered
    /// (`Settlement::by`); empty when the act ran directly or settled without an answerer.
    /// Read-only provenance for records; it grants no authority.
    fn settled_by(&self) -> Vec<Id> {
        Vec::new()
    }
    /// Narrow read-back yes/no for a shown row version's making receipt: true ONLY when `row` is
    /// given by this act's own narrowed view at `version` (serving the row into what the act was
    /// shown) AND its making receipt (`Row::stamp.basis`) recorded an Owner-opened act (`Direct`,
    /// `Named`, or `SettingOpen`). False alike for absent, hidden, stale-version, or non-opened
    /// rows; exposes no other field of the receipt. The default body answers `false`.
    fn version_made_by_owner_access(&self, view: &dyn View, row: &RowKey, version: Id) -> bool {
        let _ = (view, row, version);
        false
    }
    /// True when `person` is an active person of the vault (`Standing::In`) as the Gate read the
    /// roster for this act. Read-only fact; exposes no name, kind, key, or standing history.
    fn person_is_in(&self, person: Id) -> bool {
        let _ = person;
        false
    }
    /// The person behind an agent bound as a companion (`PeoplePart::companion_of`), only while
    /// both are active in the vault. `None` for any non-companion, inactive person, or by default.
    fn companion_of(&self, agent: Id) -> Option<Id> {
        let _ = agent;
        None
    }
    /// The place where a standing, non-archived file version with bound bytes stands (for any
    /// active pack declaring `Declaration::file_kinds`), ONLY when every reader of this act is
    /// shown that file and version through that pack's narrowed view AND the Gate's own judge
    /// admits that pack's declared read verb at that place for this act's holders (including
    /// `packs_grants_count`, pause checks, and active run cuts). `None` for absent, erased,
    /// archived, withheld, or unreadable files, or when no file pack is active. On a write verb,
    /// does not taint the act's served floor with a held file's readers.
    fn artifact_file_place(&self, file: Id, version: u64) -> Option<Place> {
        let _ = (file, version);
        None
    }
    };
}
pub(super) use methods;
