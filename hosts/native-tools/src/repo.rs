//! Read-only checks outside the guest. Only the fixed program below changes the worktree.
use super::{Assignment, Refusal, problem, runs::run_env};
use pack_program::forms::RunArgs;
use std::fs;
use std::process::Command;

// It starts from the clean commit FROM. That is the base, or the edit it mends, which it goes into: the work stays one
// commit on the base. Where git makes no commit of it (a mend back to the base's own text leaves none), the file goes
// back to what it was.
const EDIT: &str = r#"set -eu
export GIT_LITERAL_PATHSPECS=1
branch=$(git symbolic-ref HEAD)
head=$(git rev-parse HEAD)
status=$(git status --porcelain --untracked-files=all)
test "$branch" = "refs/heads/$BRANCH" && test "$head" = "$FROM" && test -z "$status" || exit 1
git ls-files --error-unmatch -- "$FILE" >/dev/null
python3 -I -c '
import os, stat
before, after = os.environb[b"BEFORE"], os.environb[b"AFTER"]
parts = os.environb[b"FILE"].split(b"/")
folder = None
for part in parts[:-1]:
    folder = os.open(part, os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=folder)
fd = os.open(parts[-1], os.O_RDWR | os.O_NOFOLLOW, dir_fd=folder)
info = os.fstat(fd)
if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
    raise SystemExit("expected a private regular file")
with os.fdopen(fd, "r+b") as f:
    data = f.read()
    pos = data.find(before)
    if not before or pos < 0 or data.find(before, pos+1) >= 0:
        raise SystemExit("expected one match")
    f.seek(pos)
    f.write(after + data[pos+len(before):])
    f.truncate()
'
mends=
test "$FROM" = "$BASE" || mends=--amend
git -c core.hooksPath=/dev/null -c commit.gpgSign=false -c user.name=Builder -c user.email=builder@example.invalid commit -q --only $mends -m 'Apply assigned edit' -- "$FILE" || {
    git -c core.hooksPath=/dev/null checkout -q HEAD -- "$FILE"
    exit 1
}
echo edited"#;

impl Assignment {
    pub(super) fn repo(&self) -> Result<&str, Refusal> {
        self.repo_dir
            .to_str()
            .ok_or_else(|| problem("The repository path must be UTF-8"))
    }

    fn git(&self, args: &[&str]) -> Result<Vec<u8>, Refusal> {
        let result = Command::new("git")
            .env_clear()
            .args([
                "--literal-pathspecs",
                "--no-optional-locks",
                "-c",
                "core.fsmonitor=false",
            ])
            .args(args)
            .current_dir(&self.repo_dir)
            .output()
            .map_err(|e| problem(e.to_string()))?;
        if !result.status.success() {
            return Err(problem(format!("git {} failed", args[0])));
        }
        Ok(result.stdout)
    }

    fn line(&self, args: &[&str]) -> Result<String, Refusal> {
        String::from_utf8(self.git(args)?)
            .map(|s| s.trim_end_matches('\n').to_owned())
            .map_err(|_| problem("Expected text from git"))
    }

    pub(super) fn validate_file(&self) -> Result<(), Refusal> {
        let mut path = self.repo_dir.clone();
        for part in self.writable_file.split('/') {
            if matches!(part, "" | "." | ".." | ".git") || part.contains(['\\', '\0']) {
                return Err(problem("Expected a simple relative file path"));
            }
            path.push(part);
            let entry = fs::symlink_metadata(&path).map_err(|e| problem(e.to_string()))?;
            if entry.is_symlink() {
                return Err(problem("Symlink in assigned file path"));
            }
        }
        let listing = self.git(&["ls-files", "--stage", "-z", "--", &self.writable_file])?;
        if !path.is_file() || !(listing.starts_with(b"100644 ") || listing.starts_with(b"100755 "))
        {
            return Err(problem("Expected a tracked regular file"));
        }
        Ok(())
    }

    pub(super) fn clean(&self, expected: &str) -> Result<(), Refusal> {
        if !self.line(&["rev-parse", "--show-prefix"])?.is_empty()
            || self.line(&["symbolic-ref", "HEAD"])? != format!("refs/heads/{}", self.branch)
            || self.line(&["rev-parse", "HEAD"])? != expected
            || !self
                .git(&["status", "--porcelain", "-z", "--untracked-files=all"])?
                .is_empty()
        {
            return Err(problem(
                "Expected the clean assigned branch at the requested commit",
            ));
        }
        // status alone can report a clean tree while the index tells Git not
        // to inspect tracked files. -v marks assume-unchanged in lower case;
        // skip-worktree entries have tag S. Only ordinary cached entries qualify.
        let tracked = self.git(&["ls-files", "-v", "-z"])?;
        if tracked
            .split_inclusive(|b| *b == 0)
            .any(|entry| !entry.starts_with(b"H "))
        {
            return Err(problem(
                "Git cannot verify all tracked files against the index",
            ));
        }
        self.validate_file()
    }

    // The text travels as two whole environment values, never as script text. An
    // environment value cannot hold a NUL byte, so neither may the text.
    pub(super) fn edit_request(
        &self,
        from: &str,
        before: &str,
        after: &str,
    ) -> Result<RunArgs, Refusal> {
        if before.is_empty() || before == after || before.contains('\0') || after.contains('\0') {
            return Err(problem(
                "Expected a nonempty match, a change and no NUL byte",
            ));
        }
        Ok(RunArgs {
            work: self.work_key.clone(),
            worktree: self.repo()?.into(),
            command: EDIT.into(),
            expect: "edited".into(),
            env: run_env(vec![
                ("FILE".into(), self.writable_file.clone()),
                ("BASE".into(), self.base_commit.clone()),
                ("FROM".into(), from.into()),
                ("BRANCH".into(), self.branch.clone()),
                ("BEFORE".into(), before.into()),
                ("AFTER".into(), after.into()),
            ]),
        })
    }

    pub(super) fn edited_head(&self) -> Result<String, Refusal> {
        let head = self.line(&["rev-parse", "HEAD"])?;
        self.clean(&head)?;
        let parents = self.line(&["rev-list", "--parents", "-1", "HEAD"])?;
        let files = self.git(&[
            "diff-tree",
            "--no-commit-id",
            "--name-only",
            "--no-renames",
            "-r",
            "-z",
            "HEAD",
        ])?;
        if parents != format!("{head} {}", self.base_commit)
            || files != format!("{}\0", self.writable_file).as_bytes()
        {
            return Err(problem(
                "Expected one commit of just the assigned file on the base",
            ));
        }
        Ok(head)
    }
}
