//! `<program> host init zsh` puts the engine's folder first on the PATH of a person's zsh, in one line of his `.zshrc`.

#[path = "../shell/mod.rs"]
mod shell;

use shell::{SYSTEM, Shell, mode, text, write};
use std::fs;

const ASKS: &str = "print -r -- \"$(command -v oneiron)\"; oneiron; print -r -- \"$PATH\"";

/// The preview is the line the install appends; the person's own lines stay as they are, also under strict options and
/// without a last newline; zsh then finds the engine first, once; another `oneiron` on the PATH is named and never run; a
/// second folder replaces the line where it stands.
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
    let (bin, other) = (zsh.home.join(".oneiron/bin"), zsh.outside("other bin"));
    let decoy = zsh.program(&other, "decoy");
    let path = format!("{0}:{1}:/usr/bin:{1}:/bin", text(&other), text(&bin));

    let (code, line, warning) = zsh.init(None, &path, &["--no-shell-changes"]);
    assert_eq!(
        (
            code,
            warning.lines().count(),
            warning.contains(text(&decoy))
        ),
        (0, 1, true),
        "{warning}"
    );
    assert_eq!(fs::read_to_string(&ours).unwrap(), mine);
    assert_eq!(zsh.init(None, &path, &[]).1, format!("{}\n", text(&ours)));
    assert_eq!(
        fs::read_to_string(&ours).unwrap(),
        format!("{mine}\n{line}")
    );
    assert!(!bin.exists() && !ran.exists());

    let engine = zsh.program(&bin, "first");
    let on_path = format!("{}:{}:/usr/bin:/bin", text(&bin), text(&other));
    assert_eq!(
        zsh.runs(None, &path, ASKS),
        [text(&engine), "first", &on_path]
    );
    assert_eq!(zsh.runs(None, "", "print -r -- \"$PATH\""), [text(&bin)]);
    assert!(ran.exists());

    write(&ours, &format!("{mine}\n{line}export AFTER=1"), 0o600);
    assert_eq!(zsh.init(None, &on_path, &[]).2, "");
    let tricky = zsh.home.join("a'b #c $(touch x) `touch y`");
    let second = zsh.program(&tricky.join("bin"), "second");
    let line = zsh
        .init(None, SYSTEM, &["--to", text(&tricky), "--no-shell-changes"])
        .1;
    for _again in 0..2 {
        assert_eq!(zsh.init(None, SYSTEM, &["--to", text(&tricky)]).0, 0);
        assert_eq!(
            (mode(&ours), fs::read_to_string(&ours).unwrap()),
            (0o600, format!("{mine}\n{line}export AFTER=1"))
        );
    }
    assert_eq!(zsh.runs(None, SYSTEM, ASKS)[..2], [text(&second), "second"]);
    assert_eq!(fs::read_dir(zsh.outside("work")).unwrap().count(), 0);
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
