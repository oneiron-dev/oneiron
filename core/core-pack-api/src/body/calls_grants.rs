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
        /// Whether `person` is active. Without a live `people.read` Grant of the calling pack at
        /// this act's place, returns false alike for a member and a stranger.
        fn person_is_in(&self, person: Id) -> bool {
            let _ = person;
            false
        }
        /// The person behind a bound companion while both are active. None unless the calling pack
        /// holds a live `people.read` Grant at this act's place.
        fn companion_of(&self, agent: Id) -> Option<Id> {
            let _ = agent;
            None
        }
        /// Same gate as `companion_of`, but tells only whether the binding is to this act's person.
        fn is_companion_of_for_whom(&self, agent: Id) -> bool {
            let _ = agent;
            false
        }
        /// The place of a standing, non-archived file version with bound bytes. Every reader must
        /// be shown both rows by the declaring pack's rules. Both the act's holders and the calling
        /// pack must pass the judge for the declared read verb at that place (`packs_grants_count`,
        /// pause and run cuts included). None alike for absent or undisclosed files. Admitted reads
        /// join this act's view on every verb, including writes.
        fn artifact_file_place(&self, file: Id, version: u64) -> Option<Place> {
            let _ = (file, version);
            None
        }
        /// True when the meet of this act's live holder readers and audience readers holds read
        /// sight overlapping `place` (evaluated over `place.world`, supporting cross-world
        /// targets). Fail-closed default (`false`) for cores that do not carry live Gate readers.
        fn readers_cover_place(&self, _place: &Place) -> bool {
            false
        }
    };
}
pub(super) use methods;
