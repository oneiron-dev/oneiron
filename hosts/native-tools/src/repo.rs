//! Read-only checks outside the guest. Only the fixed program below changes the worktree.
use super::{Assignment, FileChange, Refusal, problem};
use pack_program::forms::RunArgs;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::process::Command;

// Start at the base or amend our one commit. Plan all replacements before touching the worktree.
const CHANGE: &str = r#"set -eu
export GIT_LITERAL_PATHSPECS=1
branch=$(git symbolic-ref HEAD)
head=$(git rev-parse HEAD)
status=$(git status --porcelain --untracked-files=all)
test "$branch" = "refs/heads/$BRANCH" && test "$head" = "$FROM" && test -z "$status" || exit 1
python3 -I -c '
import json, os, stat, subprocess

def git(*args):
    return subprocess.check_output(["git", "-c", "core.hooksPath=/dev/null", *args])

created_dirs = []
created_files = []

def open_file(path, flags, creating=False):
    parts = path.split(b"/")
    folder = os.open(b".", os.O_DIRECTORY | os.O_NOFOLLOW)
    for part in parts[:-1]:
        if creating:
            try:
                os.mkdir(part, dir_fd=folder)
                created_dirs.append((os.dup(folder), part))
            except FileExistsError:
                pass
        child = os.open(part, os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=folder)
        os.close(folder)
        folder = child
    if creating:
        flags |= os.O_CREAT | os.O_EXCL
    fd = os.open(parts[-1], flags | os.O_NOFOLLOW | os.O_NONBLOCK, 0o644, dir_fd=folder)
    if creating:
        created_files.append((folder, parts[-1]))
    else:
        os.close(folder)
    info = os.fstat(fd)
    if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
        raise OSError("expected a private regular file")
    return fd

files = {}
original = {}
writes = {}
deletes = []
for change in json.loads(os.environb[b"CHANGES"]):
    path = change["path"].encode()
    if change["op"] == "create_file":
        writes[path] = change["content"].encode()
    elif change["op"] == "delete_file":
        os.close(open_file(path, os.O_RDONLY))
        deletes.append(path)
    else:
        if path not in writes:
            files[path] = os.fdopen(open_file(path, os.O_RDWR), "r+b")
            original[path] = writes[path] = files[path].read()
        data = writes[path]
        before, after = change["before"].encode(), change["after"].encode()
        pos = data.find(before)
        if not before or pos < 0 or data.find(before, pos+1) >= 0:
            raise ValueError("expected one match")
        writes[path] = data[:pos] + after + data[pos+len(before):]

if files or deletes:
    git("ls-files", "--error-unmatch", "--", *files, *deletes)

def replace(f, data):
    f.seek(0)
    f.write(data)
    f.truncate()
    f.flush()

head = os.environ["FROM"]
amend = [] if head == os.environ["BASE"] else ["--amend"]
try:
    for path, data in writes.items():
        if path not in files:
            with os.fdopen(open_file(path, os.O_WRONLY, creating=True), "wb") as f:
                f.write(data)
    for path, f in files.items():
        replace(f, writes[path])
    if deletes:
        git("rm", "--", *deletes)
        if any(os.path.lexists(path) for path in deletes):
            raise OSError("file was not removed")
    if writes:
        git("add", "--", *writes)
    staged = git("diff", "--cached", "--name-only", "--no-renames", "-z").split(b"\0")[:-1]
    if not staged or not set(staged).issubset(set(writes).union(deletes)):
        raise ValueError("expected only the assigned changes")
    git("-c", "commit.gpgSign=false", "-c", "user.name=Builder", "-c", "user.email=builder@example.invalid",
        "commit", "-q", *amend, "-m", "Apply assigned edit")
except BaseException:
    for folder, name in created_files:
        os.unlink(name, dir_fd=folder)
    for folder, name in reversed(created_dirs):
        os.rmdir(name, dir_fd=folder)
    for path, f in files.items():
        replace(f, original[path])
    if writes:
        git("reset", "-q", head, "--", *writes)
    if deletes:
        git("checkout", "-q", head, "--", *deletes)
    raise
'
echo edited"#;

fn relative(path: &str) -> bool {
    !path.contains('\\')
        && !path.chars().any(char::is_control)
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
        let target = requested.unwrap_or(&self.writable_file);
        self.check_target(target, creating)?;
        Ok(target.into())
    }

    fn check_target(&self, target: &str, creating: bool) -> Result<(), Refusal> {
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
        Ok(())
    }

    fn deletion_target(&self, path: &str) -> Result<(), Refusal> {
        if !self.allow_delete_files {
            return Err(problem("The assignment does not allow deletions"));
        }
        self.check_target(path, false)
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
        let mut added = BTreeSet::new();
        let mut deleted = Vec::new();
        let mut fields = files.split_terminator('\0');
        while let Some(status) = fields.next() {
            let rel = fields
                .next()
                .ok_or_else(|| problem("Missing changed path"))?;
            match status {
                "M" | "A" => {
                    self.check_target(rel, status == "A")?;
                    self.private_file(rel)?;
                    if status == "A" {
                        added.insert(rel);
                    }
                }
                "D" => deleted.push(rel),
                _ => return Err(problem("Unexpected kind of file change")),
            }
        }
        // A deletion can precede the addition that explains its replacement.
        for rel in deleted {
            self.deletion_target(rel)?;
            self.validate_deleted_absent(rel, &added)?;
        }
        Ok(())
    }

    fn validate_deleted_absent(&self, rel: &str, added: &BTreeSet<&str>) -> Result<(), Refusal> {
        let mut prefix = String::new();
        for part in rel.split('/') {
            prefix.push_str(part);
            let path = self.repo_dir.join(&prefix);
            match fs::symlink_metadata(&path) {
                Ok(entry) if entry.is_symlink() => {
                    return Err(problem("Symlink in assigned file path"));
                }
                Ok(entry) if prefix == rel => {
                    prefix.push('/');
                    if entry.is_dir() && added.iter().any(|a| a.starts_with(&prefix)) {
                        return Ok(());
                    }
                    break;
                }
                Ok(entry) if entry.is_file() => {
                    if added.contains(prefix.as_str()) {
                        return Ok(());
                    }
                    break;
                }
                Ok(_) => prefix.push('/'),
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
                Err(e) => return Err(problem(e.to_string())),
            }
        }
        Err(problem("Expected the deleted file to be absent"))
    }

    fn resolve_change<'a>(&self, change: &'a mut FileChange) -> Result<&'a str, Refusal> {
        match change {
            FileChange::Edit {
                path,
                before,
                after,
            } => {
                if before.is_empty()
                    || before == after
                    || before.contains('\0')
                    || after.contains('\0')
                {
                    return Err(problem(
                        "Expected a nonempty match, a change and no NUL byte",
                    ));
                }
                let target = path.get_or_insert_with(|| self.writable_file.clone());
                self.check_target(target, false)?;
                Ok(target)
            }
            FileChange::CreateFile { path, .. } => {
                self.check_target(path, true)?;
                Ok(path)
            }
            FileChange::DeleteFile { path } => {
                self.deletion_target(path)?;
                Ok(path)
            }
        }
    }

    // All changes travel as data, never as command text. JSON preserves even a NUL in a new file.
    pub(super) fn change_request(
        &self,
        from: &str,
        mut changes: Vec<FileChange>,
        replaying: bool,
    ) -> Result<RunArgs, Refusal> {
        if !(1..=32).contains(&changes.len()) {
            return Err(problem("Expected between 1 and 32 file changes"));
        }
        let mut targets = BTreeMap::new();
        for change in &mut changes {
            let editing = matches!(change, FileChange::Edit { .. });
            let creating = matches!(change, FileChange::CreateFile { .. });
            let path = self.resolve_change(change)?;
            if let Some(was_edit) = targets.insert(path, editing) {
                if editing && was_edit {
                    continue;
                }
                return Err(problem("Conflicting changes to the same path"));
            }
            // A program replays the request after the run, when created paths now exist and deleted ones do not.
            if !replaying {
                if creating {
                    self.validate_new_file(path)?;
                } else {
                    self.validate_existing_file(path)?;
                }
            }
        }
        let data = serde_json::to_string(&changes).map_err(|e| problem(e.to_string()))?;
        self.run_request(
            CHANGE,
            "edited",
            [
                ("CHANGES".into(), data),
                ("BASE".into(), self.base_commit.clone()),
                ("FROM".into(), from.into()),
                ("BRANCH".into(), self.branch.clone()),
            ],
        )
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Place;
    use proofs_host::{Machine, seats::id};
    use std::os::unix::fs::symlink;

    fn replacement(machine: &Machine, old: &str, new: &str) -> Assignment {
        let task = id("task");
        let mut a = Assignment {
            task,
            table_place: Place::whole_world(id("table")),
            work_place: Place::whole_world(id("work")),
            repo_dir: machine.folder().to_owned(),
            base_commit: String::new(),
            branch: "row".into(),
            writable_file: "src/answer.txt".into(),
            writable_files: vec!["src/".into()],
            allow_new_files: true,
            allow_delete_files: true,
            done_command: "echo green".into(),
            done_expect: "green".into(),
            work_key: task.to_hex(),
            route: "builder".into(),
            deadline_ms: 60_000,
        };
        a.git(&["init", "-q", "-b", &a.branch]).unwrap();
        let commit = |rel: &str| {
            let file = machine.folder().join(rel);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, rel).unwrap();
            a.git(&["add", rel]).unwrap();
            a.git(&[
                "-c",
                "user.name=B",
                "-c",
                "user.email=b@example.invalid",
                "commit",
                "-qm",
                rel,
            ])
            .unwrap();
        };
        commit(old);
        let base = a.line(&["rev-parse", "HEAD"]).unwrap();
        a.git(&["rm", "-q", old]).unwrap();
        commit(new);
        a.base_commit = base;
        a
    }

    #[test]
    fn validate_changes_allows_file_to_dir_and_dir_to_file_swaps() {
        for child in ["src/a/b", "src/a/b/c"] {
            for (old, new) in [("src/a", child), (child, "src/a")] {
                let machine = Machine::new();
                let a = replacement(&machine, old, new);
                let head = a.line(&["rev-parse", "HEAD"]).unwrap();
                a.clean(&head).unwrap();
            }
        }
    }

    #[test]
    fn validate_changes_rejects_stray_dir_lingering_file_and_symlink_on_delete() {
        for old in ["src/a", "src/a/b"] {
            let machine = Machine::new();
            // An addition under src/ab is not a descendant of src/a.
            let a = replacement(&machine, old, "src/ab/new");
            let path = machine.folder().join("src/a");
            let absent = "Expected the deleted file to be absent";
            if old == "src/a" {
                fs::create_dir(&path).unwrap();
                assert_eq!(a.validate_changes().unwrap_err().why, absent);
                fs::remove_dir(&path).unwrap();
            }
            symlink("missing", &path).unwrap();
            assert_eq!(
                a.validate_changes().unwrap_err().why,
                "Symlink in assigned file path"
            );
            fs::remove_file(&path).unwrap();
            fs::write(&path, "still here").unwrap();
            assert_eq!(a.validate_changes().unwrap_err().why, absent);
        }
    }
}
