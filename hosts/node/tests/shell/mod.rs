//! A person's shell under `<program> host init <shell>`: a home folder with quotes and a variable's name in its path, the
//! command run in it, the shell itself started on what the command wrote, and the refusals both shells share.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const SYSTEM: &str = "/usr/bin:/bin";

pub struct Shell {
    name: &'static str,
    /// The variable that moves the shell's configuration, and the variables of a run.
    moved_by: &'static str,
    dir: tempfile::TempDir,
    pub home: PathBuf,
}

/// Exit code, standard output, standard error.
pub type Said = (i32, String, String);

pub fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

pub fn write(path: &Path, bytes: &str, mode: u32) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

pub fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

impl Shell {
    pub fn new(name: &'static str, moved_by: &'static str) -> Shell {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("my home's \"dir\" $HOME");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir(dir.path().join("work")).unwrap();
        Shell {
            name,
            moved_by,
            dir,
            home,
        }
    }

    /// A path outside the home.
    pub fn outside(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn command(&self, program: &OsStr, home: &str, moved: Option<&str>, path: &str) -> Command {
        let mut command = Command::new(program);
        command
            .env_clear()
            .stdin(Stdio::null())
            .current_dir(self.outside("work"))
            .env("HOME", home)
            .env("PATH", path);
        command.envs(moved.map(|folder| (self.moved_by, folder)));
        command
    }

    fn ends(mut command: Command) -> Said {
        let out = command.output().unwrap();
        (
            out.status.code().unwrap(),
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    }

    /// `host init <shell>` with these arguments, in this home.
    pub fn init_in(&self, home: &str, moved: Option<&str>, path: &str, args: &[&str]) -> Said {
        let mut command = self.command(env!("CARGO_BIN_EXE_host-node").as_ref(), home, moved, path);
        command.args(["host", "init", self.name]).args(args);
        Shell::ends(command)
    }

    pub fn init(&self, moved: Option<&str>, path: &str, args: &[&str]) -> Said {
        self.init_in(text(&self.home), moved, path, args)
    }

    /// The lines an interactive shell of the person's writes for `script`.
    pub fn runs(&self, moved: Option<&str>, path: &str, script: &str) -> Vec<String> {
        let program = ["/usr/bin", "/bin", "/opt/homebrew/bin", "/usr/local/bin"]
            .iter()
            .map(|dir| Path::new(dir).join(self.name));
        let program = program
            .into_iter()
            .find(|file| file.exists())
            .expect("the shell is on this machine");
        let mut command = self.command(program.as_os_str(), text(&self.home), moved, path);
        command.args(["-i", "-c", script]);
        let (code, out, err) = Shell::ends(command);
        assert_eq!(code, 0, "{err}");
        out.lines().map(String::from).collect()
    }

    /// An `oneiron` in `folder` that says `label`.
    pub fn program(&self, folder: &Path, label: &str) -> PathBuf {
        let file = folder.join("oneiron");
        write(
            &file,
            &format!("#!/bin/sh\nprintf '%s\\n' '{label}'\n"),
            0o755,
        );
        file
    }

    /// Bad arguments are usage, a home or an engine home that is not the person's own folder is refused, and nothing is written.
    pub fn refuses_what_is_not_in_the_home(&self) {
        let home = text(&self.home);
        for args in [
            &["--unknown"][..],
            &["--to"],
            &["--to", "--no-shell-changes"],
            &["--to", "/a", "--to", "/b"],
            &["--to", "/a", "extra"],
        ] {
            let (code, out, err) = self.init(None, SYSTEM, args);
            assert_eq!(
                (code, out.as_str(), err.contains("usage:")),
                (2, "", true),
                "{args:?}"
            );
        }
        let (file, outside) = (self.home.join("file"), self.outside("outside"));
        write(&file, "not a folder", 0o644);
        fs::create_dir(&outside).unwrap();
        symlink(&outside, self.home.join("leads-out")).unwrap();
        symlink(self.outside("nothing"), self.home.join("leads-nowhere")).unwrap();
        fs::create_dir(self.home.join("engine")).unwrap();
        symlink(&outside, self.home.join("engine/bin")).unwrap();
        for bad in [
            "",
            "relative",
            text(&self.outside("missing")),
            text(&file),
            &format!("{home}/../work"),
            &format!("{home}\nx"),
        ] {
            self.refused(self.init_in(bad, None, SYSTEM, &[]), bad);
        }
        let beside = format!("{home}-other");
        let inside = [
            "sub/../.oneiron",
            "leads-out/sub",
            "leads-nowhere",
            "engine",
            "a:colon",
            "a\nline",
            "file",
        ]
        .map(|name| format!("{home}/{name}"));
        for bad in ["", "relative", text(&outside), &beside]
            .into_iter()
            .chain(inside.iter().map(String::as_str))
        {
            self.refused(self.init(None, SYSTEM, &["--to", bad]), bad);
            self.refused(
                self.init(None, SYSTEM, &["--no-shell-changes", "--to", bad]),
                bad,
            );
        }
        for bad in [
            text(&outside),
            &beside,
            &format!("{home}/../outside"),
            &inside[1],
            &inside[6],
        ] {
            self.refused(self.init(Some(bad), SYSTEM, &[]), bad);
        }
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    }

    pub fn refused(&self, (code, out, err): Said, why: &str) {
        assert_eq!(
            (code, out.as_str(), err.trim().is_empty()),
            (1, "", false),
            "{why:?}: {err}"
        );
    }

    /// A startup file that is a link, a folder, in a read-only folder or `not_ours` is refused and stays as it is.
    /// `file` names the startup file under a moved configuration.
    pub fn refuses_the_startup_files(&self, file: &str, not_ours: &[&str]) {
        let at = |name: &str| (self.home.join(name), self.home.join(name).join(file));
        let kept = self.home.join("kept");
        write(&kept, "kept", 0o644);
        for (name, target) in [("link", &kept), ("dangling", &self.outside("nothing"))] {
            let (moved, startup) = at(name);
            fs::create_dir_all(startup.parent().unwrap()).unwrap();
            symlink(target, &startup).unwrap();
            self.refused(self.init(Some(text(&moved)), SYSTEM, &[]), name);
        }
        assert_eq!(fs::read_to_string(&kept).unwrap(), "kept");
        assert!(!self.outside("nothing").exists());
        let (moved, startup) = at("folder");
        fs::create_dir_all(&startup).unwrap();
        self.refused(self.init(Some(text(&moved)), SYSTEM, &[]), "a folder");
        let (moved, startup) = at("read-only");
        let folder = startup.parent().unwrap();
        fs::create_dir_all(folder).unwrap();
        fs::set_permissions(folder, fs::Permissions::from_mode(0o555)).unwrap();
        self.refused(self.init(Some(text(&moved)), SYSTEM, &[]), "read-only");
        fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
        for (nth, bytes) in not_ours.iter().enumerate() {
            let (moved, startup) = at(&format!("not-ours-{nth}"));
            write(&startup, bytes, 0o640);
            self.refused(self.init(Some(text(&moved)), SYSTEM, &[]), bytes);
            assert_eq!(
                (
                    fs::read_to_string(&startup).unwrap().as_str(),
                    mode(&startup)
                ),
                (*bytes, 0o640)
            );
        }
    }
}
