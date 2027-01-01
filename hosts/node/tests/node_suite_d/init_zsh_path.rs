//! `<program> host init zsh` puts the engine's folder first on the PATH of a person's zsh, in one line of his `.zshrc`.

use crate::shell::{SYSTEM, Shell, text, write};
use std::fs;

const ASKS: &str = "print -r -- \"$(command -v oneiron)\"; oneiron; print -r -- \"$PATH\"";

#[test]
fn zsh_resolution_preview_warning_idempotence_and_retarget() {
    let zsh = Shell::new("zsh", "ZDOTDIR");
    let ours = zsh.home.join(".zshrc");
    let ran = zsh.outside("ran");
    let mine = format!(
        "# oneiron PATH\nsetopt RC_QUOTES KSH_ARRAYS NO_UNSET EXTENDED_GLOB GLOB_SUBST SH_WORD_SPLIT\nexport KEPT=1 # oneiron PATH backup\nprintf x >> '{}'",
        text(&ran)
    );
    write(&ours, &mine, 0o600);
    assert_eq!(zsh.init(None, SYSTEM, &[]).0, 0);
    assert_eq!(
        zsh.runs("", "print -r -- \"$PATH\""),
        [text(&zsh.home.join(".oneiron/bin"))]
    );
    fs::remove_file(&ran).unwrap();
    write(&ours, &mine, 0o600);
    zsh.check_path(&ours, ASKS, Some(&mine), "export AFTER=1", 0o600);
}

#[test]
fn retarget_preserves_unmarked_bytes_and_replaces_crlf_lines() {
    let zsh = Shell::new("zsh", "ZDOTDIR");
    let ours = zsh.home.join(".zshrc");
    let line = zsh.init(None, SYSTEM, &["--no-shell-changes"]).1;
    let kept = b"\xff\xfe\nA=1\n# oneiron PATH\n  # oneiron PATH\n\
        # old: A=1 # oneiron PATH\nA=1 # oneiron PATH helper\n\
        A=1 # oneiron path\nA=1 # oneiron PATH \necho foo# oneiron PATH\necho \"# oneiron PATH\"\n";
    for old in [
        "",
        "old # oneiron PATH\n",
        "() { local d='/a#b'; } # oneiron PATH\r\n",
        "old\t# oneiron PATH\n",
    ] {
        let after = if old.is_empty() { "" } else { "B=2" };
        fs::write(
            &ours,
            [kept.as_slice(), old.as_bytes(), after.as_bytes()].concat(),
        )
        .unwrap();
        assert_eq!(zsh.init(None, SYSTEM, &[]).0, 0);
        assert_eq!(
            fs::read(&ours).unwrap(),
            [kept.as_slice(), line.as_bytes(), after.as_bytes()].concat()
        );
    }
}

/// Nothing outside the home is written; ZDOTDIR moves the file, and two lines of the engine's are the person's to settle.
#[test]
fn refuses_outside_paths_symlinks_wrong_types_and_conflicts() {
    let zsh = Shell::new("zsh", "ZDOTDIR");
    zsh.refuses_what_is_not_in_the_home();
    zsh.refuses_the_startup_files(
        ".zshrc",
        &["export PATH=\"/one:$PATH\" # oneiron PATH\nexport PATH=\"/two:$PATH\" # oneiron PATH\n"],
    );
    zsh.refused(zsh.init(Some("relative"), SYSTEM, &[]), "relative");
    let moved = zsh.home.join("zdot 'dir'");
    fs::create_dir(&moved).unwrap();
    assert_eq!(zsh.init(Some(text(&moved)), SYSTEM, &[]).0, 0);
    assert_eq!(
        zsh.init(Some(""), SYSTEM, &[]).1,
        format!("{}\n", text(&zsh.home.join(".zshrc")))
    );
    assert!(moved.join(".zshrc").exists());
}
