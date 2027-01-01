//! The confinement of a program that is not the Owner's own (row seat-sandbox; M2-03 of the batch read of M2). A
//! seat's program runs as the vault's OS user, and the OS alone would hand it the vault's key and data folders and
//! the user's units. So it is started inside bubblewrap (`bwrap`, user namespaces; no privilege asked):
//!
//! - the whole file system as it stands, but each hidden folder (the vault's data and keys, and each the Owner names)
//!   covered by an empty read-only folder: what was there can be neither read nor written;
//! - a PID namespace of its own with its own `/proc`: no process of the host, the vault's host and its units
//!   included, can be seen or signalled, and no `/proc/<pid>/root` leads around a hidden folder;
//! - the user's service manager out of reach (its bus and the `systemd` folder of the user's runtime folder), so
//!   no unit can be stopped, started or signalled through it.
//!
//! The worktree, the network, the toolchains and the seats' side of the door stay as they are: a seat builds and
//! tests in its worktree and speaks to the vault through its own keyed door. A kept path (the seats' socket) that
//! lies inside a hidden folder is bound back. Without `bwrap` on the machine the program is not started.

use std::ffi::{OsStr, OsString};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The program that confines.
pub const BWRAP: &str = "bwrap";

/// What a confined program does not reach, and what it keeps.
#[derive(Clone, Debug, Default)]
pub struct Confine {
    hidden: Vec<PathBuf>,
    kept: Vec<PathBuf>,
}

impl Confine {
    /// Hides each folder of `hidden`; each path of `kept` stays reachable even inside one of them.
    pub fn new<P: AsRef<Path>, K: AsRef<Path>>(hidden: &[P], kept: &[K]) -> Confine {
        Confine { hidden: hidden.iter().map(|p| p.as_ref().to_path_buf()).collect(), kept: kept.iter().map(|k| k.as_ref().to_path_buf()).collect() }
    }

    /// The folders hidden, as their real paths at this moment (a folder that is not there is not hidden; one inside
    /// another hidden folder is hidden with it).
    pub fn hidden_now(&self) -> Vec<PathBuf> {
        let mut real: Vec<PathBuf> = self.hidden.iter().filter_map(|p| std::fs::canonicalize(p).ok()).filter(|p| p.is_dir()).collect();
        real.sort();
        real.dedup();
        let all = real.clone();
        real.retain(|p| !all.iter().any(|q| q != p && p.starts_with(q)));
        real
    }

    /// `program args...` started confined, in `folder` when one is named.
    pub fn command<S: AsRef<OsStr>>(&self, program: &str, args: &[S], folder: Option<&Path>) -> Command {
        let mut command = Command::new(BWRAP);
        command.args(self.args(program, args, folder));
        command
    }

    /// The arguments of `bwrap` that start `program args...` confined, in `folder` when one is named.
    pub fn args<S: AsRef<OsStr>>(&self, program: &str, args: &[S], folder: Option<&Path>) -> Vec<OsString> {
        let mut out: Vec<OsString> = ["--dev-bind", "/", "/", "--unshare-pid", "--proc", "/proc"].iter().map(OsString::from).collect();
        let mut put = |words: &[&OsStr]| out.extend(words.iter().map(|w| w.to_os_string()));
        let hidden = self.hidden_now();
        for folder in &hidden {
            put(&["--tmpfs".as_ref(), folder.as_os_str()]);
        }
        for kept in self.kept.iter().filter_map(|k| std::fs::canonicalize(k).ok()) {
            if hidden.iter().any(|h| kept.starts_with(h)) {
                put(&["--bind".as_ref(), kept.as_os_str(), kept.as_os_str()]);
            }
        }
        for folder in &hidden {
            put(&["--remount-ro".as_ref(), folder.as_os_str()]);
        }
        let (bus, units) = service_manager();
        if bus.exists() {
            put(&["--ro-bind".as_ref(), "/dev/null".as_ref(), bus.as_os_str()]);
        }
        if units.is_dir() {
            put(&["--tmpfs".as_ref(), units.as_os_str(), "--remount-ro".as_ref(), units.as_os_str()]);
        }
        if let Some(folder) = folder {
            put(&["--chdir".as_ref(), folder.as_os_str()]);
        }
        put(&["--".as_ref(), program.as_ref()]);
        out.extend(args.iter().map(|a| a.as_ref().to_os_string()));
        out
    }
}

/// The user's service manager: the bus socket and the `systemd` folder of the user's runtime folder.
fn service_manager() -> (PathBuf, PathBuf) {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(|| {
        let uid = std::fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(0);
        PathBuf::from(format!("/run/user/{uid}"))
    });
    (runtime.join("bus"), runtime.join("systemd"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    // A confined program must not stop or start the user's units through its bus.
    #[test]
    fn a_confined_program_cannot_reach_the_service_manager_bus() {
        const PROBE: &str = "ONEIRON_CONFINE_BUS_PROBE";
        if std::env::var_os(PROBE).is_some() {
            let runtime = PathBuf::from(
                std::env::var_os("XDG_RUNTIME_DIR").expect("XDG_RUNTIME_DIR set for bus probe"),
            );
            let bus = runtime.join("bus");
            assert!(bus.exists(), "bus probe expects {bus:?} to exist");
            let args = Confine::default().args("sh", &["-c", "true"], None);
            let shown: Vec<String> = args
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            let at = shown.windows(3).position(|w| {
                w[0] == "--ro-bind" && w[1] == "/dev/null" && w[2] == bus.to_string_lossy()
            });
            assert!(at.is_some(), "the bus is left visible in {shown:?}");
            return;
        }

        let dir = tempfile::tempdir().expect("a folder");
        let runtime = dir.path().join("runtime");
        let bus = runtime.join("bus");
        std::fs::create_dir_all(&runtime).expect("a folder");
        std::fs::write(&bus, "").expect("a bus socket stands there");
        let test =
            "outside::confine::tests::a_confined_program_cannot_reach_the_service_manager_bus";
        let out = Command::new(std::env::current_exe().expect("this test program"))
            .args(["--exact", test, "--nocapture"])
            .env(PROBE, "1")
            .env("XDG_RUNTIME_DIR", &runtime)
            .output()
            .expect("bus probe runs");
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success() && stdout.contains("1 passed"),
            "bus probe failed ({:?}): {stdout}{stderr}",
            out.status
        );
    }

    #[test]
    fn a_confined_program_neither_reads_nor_writes_a_hidden_folder_nor_sees_the_host_and_works_in_its_folder() {
        let dir = tempfile::tempdir().expect("a folder");
        let data = dir.path().join("data");
        let keys = data.join("keys");
        let work = dir.path().join("work");
        for f in [&keys, &work] {
            std::fs::create_dir_all(f).expect("a folder");
        }
        std::fs::write(data.join("rows"), "the vault's rows").expect("a file");
        std::fs::write(keys.join("key"), "the vault's key").expect("a file");
        let seat = data.join("seat");
        std::fs::write(&seat, "the seats' side").expect("a file");
        let confine = Confine::new(&[&data, &keys], &[&seat]);
        assert_eq!(confine.hidden_now(), vec![std::fs::canonicalize(&data).expect("real")], "keys is hidden with data");
        let host = std::process::id();
        let line = format!(
            "cat '{rows}' 2>/dev/null && echo READ; cat '{key}' 2>/dev/null && echo READ; echo x > '{data}/new' 2>/dev/null && echo WROTE; \
             kill -0 {host} 2>/dev/null && echo SIGNALLED; ls /proc/{host} >/dev/null 2>&1 && echo SEEN; cat '{seat}'; echo built > out; cat out",
            rows = data.join("rows").display(),
            key = keys.join("key").display(),
            data = data.display(),
            seat = seat.display(),
        );
        let mut command = confine.command("sh", &["-c", &line], Some(&work));
        let args: Vec<_> = command.get_args().map(|a| a.to_str().unwrap()).collect();
        let path = |p: &Path| std::fs::canonicalize(p).unwrap().into_os_string().into_string().unwrap();
        let data_path = path(&data);
        let seat_path = path(&seat);
        assert_eq!(command.get_program(), "bwrap");
        let prefix = [
            "--dev-bind", "/", "/", "--unshare-pid", "--proc", "/proc",
            "--tmpfs", &data_path, "--bind", &seat_path, &seat_path,
            "--remount-ro", &data_path,
        ];
        assert!(args.starts_with(&prefix), "{args:?}");
        assert!(args.ends_with(&[
            "--chdir", work.to_str().unwrap(), "--", "sh", "-c", &line,
        ]));
        let output = command.stdin(Stdio::null()).output();
        #[cfg(not(target_os = "linux"))]
        if let Err(error) = &output {
            assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
            assert!(!work.join("out").exists() && !data.join("new").exists());
            return;
        }
        let out = output.expect("bwrap runs");
        let said = String::from_utf8_lossy(&out.stdout).into_owned()
            + &String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{said}");
        for word in ["READ", "WROTE", "SIGNALLED", "SEEN", "the vault's"] {
            assert!(!said.contains(word), "{word} in {said}");
        }
        assert!(said.contains("the seats' side") && said.contains("built"), "{said}");
        assert_eq!(std::fs::read_to_string(work.join("out")).expect("written in its folder"), "built\n");
        assert!(!data.join("new").exists());
    }
}
