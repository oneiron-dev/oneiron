//! `oneiron host init --shells` puts the installed command first in the paths of both shells, says what it would write
//! when it is asked to, and writes nothing it need not.
use proofs_host::output_of;
use proofs_host::program::{program, said, script};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Person {
    folder: tempfile::TempDir,
}

impl Person {
    fn new() -> Person {
        let person = Person {
            folder: tempfile::Builder::new()
                .prefix("init shells ")
                .tempdir()
                .unwrap(),
        };
        fs::create_dir_all(person.at("config/fish")).unwrap();
        fs::write(person.at(".zshrc"), "export KEPT=1\n").unwrap();
        script(
            person.folder.path(),
            "staged",
            "#!/bin/sh\necho installed\n",
        );
        person
    }

    fn at(&self, path: &str) -> PathBuf {
        self.folder.path().join(path)
    }

    /// `host init` with these words, and `first` before the system's folders in the path.
    fn init(&self, first: &Path, words: &[&str], to: &Path) -> Output {
        let path = std::env::join_paths([first, Path::new("/usr/bin"), Path::new("/bin")]).unwrap();
        let mut init = Command::new(program());
        init.env_clear()
            .env("HOME", self.folder.path())
            .env("ZDOTDIR", self.folder.path())
            .env("XDG_CONFIG_HOME", self.at("config"))
            .env("PATH", path);
        output_of(init.args(["host", "init"]).args(words).arg("--to").arg(to))
    }

    fn started(&self) -> (String, Option<String>) {
        (
            fs::read_to_string(self.at(".zshrc")).unwrap(),
            fs::read_to_string(self.at("config/fish/conf.d/oneiron.fish")).ok(),
        )
    }
}

#[test]
fn shells_install_configures_both_shells_preserves_settings_and_stays_idempotent() {
    let person = Person::new();
    let (engine, staged) = (person.at("my engine"), person.at("staged"));
    let from = staged.to_str().unwrap();
    let nowhere = person.at("nothing");
    let install = |more: &[&str], first: &Path| {
        person.init(
            first,
            &[&["--shells", "--from", from], more].concat(),
            &engine,
        )
    };
    let each = |shell| said(person.init(&nowhere, &[shell, "--no-shell-changes"], &engine));
    let (zsh, fish) = (each("zsh"), each("fish"));
    let told = said(install(&["--no-shell-changes"], &nowhere));
    assert_eq!(told, format!("{zsh}{fish}"));
    assert_eq!(person.started(), ("export KEPT=1\n".into(), None));
    assert_eq!(
        fs::read(engine.join("bin/oneiron")).unwrap(),
        fs::read(&staged).unwrap()
    );

    let once = install(&[], &nowhere);
    assert!(once.status.success() && once.stderr.is_empty(), "{once:?}");
    let started = person.started();
    assert_eq!(started, (format!("export KEPT=1\n{zsh}"), Some(fish)));
    said(install(&[], &nowhere));
    assert_eq!(person.started(), started, "said once, however often");

    // Another command of the name that comes earlier in the path is named, and left where it is.
    fs::create_dir(person.at("earlier")).unwrap();
    let earlier = script(&person.at("earlier"), "oneiron", "#!/bin/sh\n");
    let warned = install(&[], &person.at("earlier"));
    let warned = String::from_utf8(warned.stderr).unwrap();
    assert!(
        warned.lines().count() == 1
            && warned.contains(earlier.to_str().unwrap())
            && earlier.exists(),
        "{warned}"
    );
}

/// A person without fish gets none, and the command is never installed over a start-up file.
#[test]
fn missing_fish_dir_skips_fish_cleanly_while_updating_zsh() {
    let person = Person::new();
    fs::remove_dir(person.at("config/fish")).unwrap();
    let staged = person.at("staged");
    let words = ["--shells", "--from", staged.to_str().unwrap()];
    for to in [".zshrc", ".zshrc/nested", "config/fish/conf.d/oneiron.fish"] {
        let refused = person.init(&person.at("nothing"), &words, &person.at(to));
        assert_eq!(refused.status.code(), Some(1), "{to}");
        assert_eq!(person.started(), ("export KEPT=1\n".into(), None));
    }
    said(person.init(&person.at("nothing"), &words, &person.at("engine")));
    assert!(person.started().0.contains("engine/bin") && !person.at("config/fish").exists());
}
