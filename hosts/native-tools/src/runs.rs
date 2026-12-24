use super::{Assignment, CallerPort, Id, Refusal, bridge::call, problem};
use pack_program::{
    forms::{RunArgs, RunSeen, Started, State},
    verbs,
};
use std::time::{Duration, Instant};

// Every run passes only non-clobbering defaults before the step's own pairs. PATH, HOME
// and TMPDIR belong to the host's process port (its toolchain and private scratch).
const BASE_ENV: [(&str, &str); 2] = [("GIT_CONFIG_NOSYSTEM", "1"), ("LC_ALL", "C")];

pub(super) fn run_env(pairs: Vec<(String, String)>) -> Vec<(String, String)> {
    BASE_ENV
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .chain(pairs)
        .collect()
}

pub(super) fn last_line(run: &RunSeen) -> Option<&str> {
    // The pack ignores trailing whitespace, but the builder requires an exact line.
    run.last_lines
        .iter()
        .rev()
        .find(|s| !s.is_empty())
        .map(String::as_str)
}

pub(super) fn passed(run: &RunSeen) -> bool {
    run.state == State::Ended
        && run.exit == Some(0)
        && run.passed
        && run.printed
        && last_line(run) == Some(run.expect.as_str())
}

// The work key names a series, not a single command. Never follow a different
// caller's run or wait for a replacement command to finish under that key.
fn receipt_id<'a>(seen: &'a RunSeen, request: &RunArgs, holder: Id) -> Result<&'a String, Refusal> {
    if seen.who != holder
        || seen.work != request.work
        || seen.worktree != request.worktree
        || seen.command != request.command
        || seen.expect != request.expect
    {
        return Err(problem("Receipt is for another run"));
    }
    seen.receipt
        .as_ref()
        .filter(|id| !id.is_empty())
        .ok_or_else(|| problem("Missing run receipt"))
}

// The host read the tree before the program started: no run of another commit,
// nor of changed tracked files, stands for this one.
fn of_head(seen: RunSeen, head: &str) -> Result<RunSeen, Refusal> {
    if seen.commit.as_deref() != Some(head) || seen.changed {
        return Err(problem("Expected the run on the clean requested commit"));
    }
    Ok(seen)
}

impl Assignment {
    pub(super) fn read_run(&self, port: &mut dyn CallerPort) -> Result<RunSeen, Refusal> {
        call(port, self.table_place, verbs::READ, &self.work_key)
    }

    // The request names the commit it checks. The same command after a mend is another run, and told again of the
    // same commit it is the same one: a journal that makes no step twice tells the two apart by these bytes alone.
    pub(super) fn check_request(&self, head: &str) -> Result<RunArgs, Refusal> {
        Ok(RunArgs {
            work: self.work_key.clone(),
            worktree: self.repo()?.into(),
            command: self.done_command.clone(),
            expect: self.done_expect.clone(),
            env: run_env(vec![("CHECKED_COMMIT".into(), head.into())]),
        })
    }

    pub(super) fn run(
        &self,
        port: &mut dyn CallerPort,
        holder: Id,
        head: &str,
        request: RunArgs,
    ) -> Result<RunSeen, Refusal> {
        if let Some(seen) = port.run_now(&request, &|| self.clean(head)) {
            return of_head(seen?, head);
        }
        self.start(port, head, &request)?;
        self.follow(port, holder, head, &request)
    }

    pub(super) fn start(
        &self,
        port: &mut dyn CallerPort,
        head: &str,
        request: &RunArgs,
    ) -> Result<(), Refusal> {
        self.clean(head)?;
        let started: Started = call(port, self.table_place, verbs::RUN, request)?;
        if started.work != request.work || started.state != State::Running {
            return Err(problem("The assigned run did not start"));
        }
        Ok(())
    }

    pub(super) fn follow(
        &self,
        port: &mut dyn CallerPort,
        holder: Id,
        head: &str,
        request: &RunArgs,
    ) -> Result<RunSeen, Refusal> {
        of_head(self.poll(port, request, holder)?, head)
    }

    fn poll(
        &self,
        port: &mut dyn CallerPort,
        request: &RunArgs,
        holder: Id,
    ) -> Result<RunSeen, Refusal> {
        let start = port.now().0;
        let clock = Instant::now();
        let limit = Duration::from_millis(self.deadline_ms);
        // program.read answers the newest run under the work key, so the first read after
        // the start is this run: pin its receipt, then follow only that run.
        let mut receipt = None;
        let mut pause = Duration::from_millis(10);
        loop {
            let seen = self.read_run(port)?;
            let id = receipt_id(&seen, request, holder)?;
            if receipt.get_or_insert_with(|| id.clone()) != id {
                return Err(problem("Run receipt is stale or superseded"));
            }
            match seen.state {
                State::Ended => return Ok(seen),
                State::Cut => return Err(problem("Run was cut short")),
                State::Stopped => return Err(problem("Run was stopped")),
                State::Running => (),
            }
            if port.now().0.saturating_sub(start) >= self.deadline_ms || clock.elapsed() >= limit {
                return Err(problem("Run did not end within the deadline"));
            }
            // Each read is a whole guarded act with its receipts: back off rather than flood them.
            std::thread::sleep(pause);
            pause = (pause * 2).min(Duration::from_secs(1));
        }
    }
}
