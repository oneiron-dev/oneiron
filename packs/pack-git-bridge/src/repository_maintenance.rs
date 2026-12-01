// PORTED FROM crates/oneiron/src/origin/smart_http/maintain.rs @ fc850abbb26
//! Packing a served repository's folder (`git gc --auto`), its pure half: the closed command, the decision after
//! each git run, and the tally of a run over the repositories (the store half,
//! `crates/oneiron-store/src/origin/smart_http/maintain.rs`, holds the settings). A push comes before it and a stop
//! ends it: the lock, the run, the stop and the time-out are the organ's host's and the job `git.maintain`'s.

/// gc's command named by configuration: a list, run through a shell. A repository that names one is refused.
pub const GC_COMMAND_KEY: &str = "gc.recentObjectsHook";
/// Settings pinned on every maintenance command: nothing detaches or outlives it, no daemon, signer or hook runs.
pub const PINNED: [&str; 9] = [
    "gc.autoDetach=false",
    "maintenance.autoDetach=false",
    "maintenance.auto=false",
    "core.fsmonitor=false",
    "core.hooksPath=/dev/null",
    "gpg.program=false",
    "gpg.ssh.program=false",
    "gpg.x509.program=false",
    "commit.gpgSign=false",
];

/// The arguments after the git binary: the pinned settings, then `rest`.
#[must_use]
pub fn maintenance_argv(rest: &[&str]) -> Vec<String> {
    let mut argv = Vec::with_capacity(PINNED.len() * 2 + rest.len());
    for pinned in PINNED {
        argv.extend(["-c".to_owned(), pinned.to_owned()]);
    }
    argv.extend(rest.iter().map(|arg| (*arg).to_owned()));
    argv
}

/// The first run: does the repository's configuration name a command gc would run?
#[must_use]
pub fn config_check_argv() -> Vec<String> {
    maintenance_argv(&["config", "--get-all", GC_COMMAND_KEY])
}

/// The second run.
#[must_use]
pub fn gc_argv() -> Vec<String> {
    maintenance_argv(&["gc", "--auto", "--quiet"])
}

/// The closed environment: no system or global configuration, no replace objects, and `PATH` as the host hands it.
#[must_use]
pub fn maintenance_env(git_dir: &str, inherited_path: &str) -> Vec<(String, String)> {
    [
        ("GIT_DIR", git_dir),
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_NO_REPLACE_OBJECTS", "1"),
        ("PATH", inherited_path),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value.to_owned()))
    .collect()
}

/// How one git run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitRunEnd {
    /// It exited with this code (`None`: ended by a signal).
    Exited(Option<i32>),
    /// The stop asked it to end.
    Stopped,
    TimedOut,
}

/// What maintenance of one repository came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GcOutcome {
    Done,
    Stopped,
    Refused,
    Failed,
}

/// After the configuration check: `None` runs gc; `git config` exits 1 when the key is not set, 0 when it is
/// (refused), and anything else fails.
#[must_use]
pub fn after_config_check(end: GitRunEnd) -> Option<GcOutcome> {
    match end {
        GitRunEnd::Exited(Some(1)) => None,
        GitRunEnd::Exited(Some(0)) => Some(GcOutcome::Refused),
        GitRunEnd::Exited(_) | GitRunEnd::TimedOut => Some(GcOutcome::Failed),
        GitRunEnd::Stopped => Some(GcOutcome::Stopped),
    }
}

/// After gc itself.
#[must_use]
pub fn after_gc(end: GitRunEnd) -> GcOutcome {
    match end {
        GitRunEnd::Exited(Some(0)) => GcOutcome::Done,
        GitRunEnd::Exited(_) | GitRunEnd::TimedOut => GcOutcome::Failed,
        GitRunEnd::Stopped => GcOutcome::Stopped,
    }
}

/// What one run over the served repositories did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MaintenanceTally {
    pub repositories: u64,
    pub maintained: u64,
    /// Left for a later run: a writer held or asked for the repository, the host had no room, or a stop came.
    pub deferred: u64,
    pub failed: u64,
    /// Left because the repository's own configuration names a command gc would run.
    pub refused: u64,
}

impl MaintenanceTally {
    /// Counts one repository's outcome.
    pub fn count(&mut self, outcome: GcOutcome) {
        let slot = match outcome {
            GcOutcome::Done => &mut self.maintained,
            GcOutcome::Stopped => &mut self.deferred,
            GcOutcome::Refused => &mut self.refused,
            GcOutcome::Failed => &mut self.failed,
        };
        *slot = slot.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_naming_a_gc_command_is_refused_and_a_stop_defers() {
        assert_eq!(after_config_check(GitRunEnd::Exited(Some(1))), None);
        assert_eq!(after_config_check(GitRunEnd::Exited(Some(0))), Some(GcOutcome::Refused));
        assert_eq!(after_config_check(GitRunEnd::Exited(Some(2))), Some(GcOutcome::Failed));
        assert_eq!(after_config_check(GitRunEnd::Stopped), Some(GcOutcome::Stopped));
        assert_eq!(after_gc(GitRunEnd::Exited(Some(0))), GcOutcome::Done);
        assert_eq!(after_gc(GitRunEnd::TimedOut), GcOutcome::Failed);
        let mut tally = MaintenanceTally::default();
        tally.count(GcOutcome::Stopped);
        tally.count(GcOutcome::Done);
        assert_eq!((tally.deferred, tally.maintained), (1, 1));
    }

    #[test]
    fn the_commands_are_closed() {
        let gc = gc_argv();
        assert_eq!(&gc[gc.len() - 3..], ["gc", "--auto", "--quiet"]);
        assert!(gc.contains(&"core.hooksPath=/dev/null".to_owned()));
        assert_eq!(config_check_argv().last().unwrap(), GC_COMMAND_KEY);
        assert!(maintenance_env("/r", "/bin").contains(&("GIT_CONFIG_GLOBAL".to_owned(), "/dev/null".to_owned())));
    }
}
