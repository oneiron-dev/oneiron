//! Pack's Setting keys, named once here so the Gate and a pack's builder read the same name.

/// Pack's Setting keys. `core_pack::setting_keys` declares them.
pub mod keys {
    use core_base::register::Name;
    /// Whether code an install, a replace or an upgrade brings waits as a candidate until its own tests pass (PK-2).
    /// A boolean, the Owner's (risky); off by default. Off: a pack with code comes into force at once, its answer
    /// carries [`crate::pack::warnings::CODE_NOT_TESTED_YET`], and its tests still run at their tick with the verdict
    /// recorded. On: the code waits as a candidate until a passing verdict or a lifted hold. An unreadable value reads on.
    pub const HOLD_CODE_UNTIL_ITS_TESTS_PASS: Name = Name::new("pack.hold_code_until_its_tests_pass");
    /// Whether every changed declaration of a compiled pack waits for the Owner's `pack.accept_upgrade`,
    /// even when it asks nothing beyond the version in force (`Widening::is_empty()`). A boolean, the
    /// Owner's (risky); off by default. Off: a newer compiled pack declaration that asks nothing beyond
    /// the version in force lands automatically at open, keeping its Grant (PK-6) and owing its test run.
    /// On: every change waits for `pack.accept_upgrade`. An unreadable value reads on.
    pub const ASK_ON_EVERY_UPGRADE: Name = Name::new("pack.ask_on_every_upgrade");
}

/// The plain warning words of Pack's answers: the act went through, and the answer says what to know.
pub mod warnings {
    use core_base::register::Name;
    /// The pack's code is in force and its own tests have not passed yet: they run at the next tick and their verdict
    /// is recorded on the catalogue row (`keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS` is off).
    pub const CODE_NOT_TESTED_YET: Name = Name::new("pack.code_not_tested_yet");
    /// The pack's code is in force and its own tests ran and FAILED for this hash: a failed verdict switches nothing
    /// off, so the code keeps running; the catalogue listing carries the verdict. Answered by an install of that hash
    /// and by `pack.record_verdict` when it records the failure.
    pub const CODE_TESTS_FAILED: Name = Name::new("pack.code_tests_failed");
    /// `pack.lift_hold` found no hold on the pack (it is in force, off, or nothing of it waits): nothing was written.
    pub const NOTHING_WAS_HELD: Name = Name::new("pack.nothing_was_held");
}
