//! Read-only checks outside the guest. Only the fixed program below changes the worktree.
use super::{Assignment, Refusal, problem, runs::run_env};
use pack_program::forms::RunArgs;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::process::Command;

// Start at the base or amend our one commit. Only undo a creation if the exclusive open succeeded.
const CHANGE: &str = r#"set -eu
export GIT_LITERAL_PATHSPECS=1
branch=$(git symbolic-ref HEAD)
head=$(git rev-parse HEAD)
status=$(git status --porcelain --untracked-files=all)
test "$branch" = "refs/heads/$BRANCH" && test "$head" = "$FROM" && test -z "$status" || exit 1
if test "$OP" = edit; then
    git ls-files --error-unmatch -- "$FILE" >/dev/null
fi
python3 -I -c '
import os, stat
creating = os.environ["OP"] == "create_file"
parts = os.environb[b"FILE"].split(b"/")
folder = os.open(b".", os.O_DIRECTORY | os.O_NOFOLLOW)
for part in parts[:-1]:
    if creating:
        try:
            os.mkdir(part, dir_fd=folder)
        except FileExistsError:
            pass
    child = os.open(part, os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=folder)
    os.close(folder)
    folder = child
if creating:
    import json
    data = json.loads(os.environb[b"CONTENT"]).encode("utf-8")
    fd = os.open(parts[-1], os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o644, dir_fd=folder)
    try:
        with os.fdopen(fd, "wb") as f:
            if os.fstat(fd).st_nlink != 1:
                raise OSError("expected a private file")
            f.write(data)
    except OSError:
        os.unlink(parts[-1], dir_fd=folder)
        raise
else:
    before, after = os.environb[b"BEFORE"], os.environb[b"AFTER"]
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
commit() {
    if test "$OP" = create_file; then
        git add -- "$FILE" || return 1
    fi
    git -c core.hooksPath=/dev/null -c commit.gpgSign=false -c user.name=Builder -c user.email=builder@example.invalid commit -q $mends -m 'Apply assigned edit' --only -- "$FILE"
}
commit || {
    if test "$OP" = create_file; then
        rm -f -- "$FILE"
        git reset -q HEAD -- "$FILE"
    else
        git -c core.hooksPath=/dev/null checkout -q HEAD -- "$FILE"
    fi
    exit 1
}
echo edited"#;

fn relative(path: &str) -> bool {
    !path.contains(['\\', '\0'])
        && path
            .split('/')
            .all(|part| !matches!(part, "" | "." | ".." | ".git"))
}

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

    /// Resolve the default before checking the host's grants. A directory grant includes its final slash.
    pub fn resolve_target_path(
        &self,
        requested: Option<&str>,
        creating: bool,
    ) -> Result<String, Refusal> {
        let target = requested.unwrap_or(self.writable_file.as_str());
        if !relative(target) {
            return Err(problem("Expected a simple relative file path"));
        }
        if creating && !self.allow_new_files {
            return Err(problem("The assignment does not allow new files"));
        }
        let allowed = std::iter::once(&self.writable_file)
            .chain(&self.writable_files)
            .any(|entry| {
                entry == target
                    || entry
                        .strip_suffix('/')
                        .is_some_and(|dir| relative(dir) && target.starts_with(entry))
            });
        if !allowed {
            return Err(problem("The file is not assigned for writing"));
        }
        Ok(target.into())
    }

    // No later component can exist if a parent is absent. A dangling link is never absence.
    fn metadata(&self, rel: &str) -> Result<Option<fs::Metadata>, Refusal> {
        let mut path = self.repo_dir.clone();
        let mut last = None;
        for part in rel.split('/') {
            path.push(part);
            match fs::symlink_metadata(&path) {
                Ok(entry) if entry.is_symlink() => {
                    return Err(problem("Symlink in assigned file path"));
                }
                Ok(entry) => last = Some(entry),
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(problem(e.to_string())),
            }
        }
        Ok(last)
    }

    fn private_file(&self, rel: &str) -> Result<(), Refusal> {
        if !self
            .metadata(rel)?
            .is_some_and(|m| m.is_file() && m.nlink() == 1)
        {
            return Err(problem("Expected a private regular file"));
        }
        Ok(())
    }

    fn validate_existing_file(&self, rel: &str) -> Result<(), Refusal> {
        self.private_file(rel)?;
        let listing = self.git(&["ls-files", "--stage", "-z", "--", rel])?;
        if !(listing.starts_with(b"100644 ") || listing.starts_with(b"100755 ")) {
            return Err(problem("Expected a tracked regular file"));
        }
        Ok(())
    }

    fn validate_new_file(&self, rel: &str) -> Result<(), Refusal> {
        if self.metadata(rel)?.is_some()
            || !self
                .git(&["ls-files", "--stage", "-z", "--", rel])?
                .is_empty()
        {
            return Err(problem("Expected a new, untracked file"));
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
        if expected != self.base_commit {
            self.validate_changes()?;
        }
        Ok(())
    }

    // Recheck the whole amended change, including after the done command and before hand-in.
    fn validate_changes(&self) -> Result<(), Refusal> {
        let files = self.line(&[
            "diff-tree",
            "--no-commit-id",
            "--name-status",
            "--no-renames",
            "-r",
            "-z",
            "HEAD",
        ])?;
        if files.is_empty() {
            return Err(problem("Expected a nonempty edit"));
        }
        let mut fields = files.split_terminator('\0');
        while let Some(status) = fields.next() {
            let creating = match status {
                "M" => false,
                "A" => true,
                _ => return Err(problem("Expected only edits and new files")),
            };
            let rel = fields
                .next()
                .ok_or_else(|| problem("Missing changed path"))?;
            self.resolve_target_path(Some(rel), creating)?;
            self.private_file(rel)?;
        }
        Ok(())
    }

    // The text travels as two whole environment values, never as script text. An
    // environment value cannot hold a NUL byte, so neither may the text.
    pub(super) fn edit_request(
        &self,
        from: &str,
        path: &str,
        before: &str,
        after: &str,
    ) -> Result<RunArgs, Refusal> {
        if before.is_empty() || before == after || before.contains('\0') || after.contains('\0') {
            return Err(problem(
                "Expected a nonempty match, a change and no NUL byte",
            ));
        }
        self.validate_existing_file(path)?;
        self.change_request(
            from,
            path,
            &[("OP", "edit"), ("BEFORE", before), ("AFTER", after)],
        )
    }

    pub(super) fn create_file_request(
        &self,
        from: &str,
        path: &str,
        content: &str,
    ) -> Result<RunArgs, Refusal> {
        self.validate_new_file(path)?;
        // Quote the whole string as data so even a NUL in the new file survives the environment.
        let content = serde_json::to_string(content).map_err(|e| problem(e.to_string()))?;
        self.change_request(from, path, &[("OP", "create_file"), ("CONTENT", &content)])
    }

    fn change_request(
        &self,
        from: &str,
        path: &str,
        fields: &[(&str, &str)],
    ) -> Result<RunArgs, Refusal> {
        let mut env = run_env(vec![
            ("FILE".into(), path.into()),
            ("BASE".into(), self.base_commit.clone()),
            ("FROM".into(), from.into()),
            ("BRANCH".into(), self.branch.clone()),
        ]);
        env.extend(
            fields
                .iter()
                .map(|&(key, value)| (key.into(), value.into())),
        );
        Ok(RunArgs {
            work: self.work_key.clone(),
            worktree: self.repo()?.into(),
            command: CHANGE.into(),
            expect: "edited".into(),
            env,
        })
    }

    pub(super) fn edited_head(&self) -> Result<String, Refusal> {
        let head = self.line(&["rev-parse", "HEAD"])?;
        self.clean(&head)?;
        let parents = self.line(&["rev-list", "--parents", "-1", "HEAD"])?;
        if head == self.base_commit || parents != format!("{head} {}", self.base_commit) {
            return Err(problem("Expected one commit on the base"));
        }
        Ok(head)
    }
}
