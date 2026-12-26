//! `<program> host init fish` puts the engine's folder first on the PATH of a person's fish, in one file of its own.

#[path = "../shell/mod.rs"]
mod shell;

use shell::{SYSTEM, Shell, mode, text, write};
use std::fs;

const ASKS: &str =
    "printf '%s\\n' (command -s oneiron); oneiron; printf '%s\\n' (string join : -- $PATH)";

/// The preview writes nothing and is what the install writes; fish then finds the engine first, once, whatever its folder
/// is called; another `oneiron` on the PATH is named and never run; a second folder replaces the first.
#[test]
fn fish_resolution_preview_warning_idempotence_and_retarget() {
    let fish = Shell::new("fish", "XDG_CONFIG_HOME");
    let conf_d = fish.home.join(".config/fish/conf.d");
    let ran = fish.outside("ran");
    write(
        &conf_d.join("00-other.fish"),
        &format!("printf x >> \"{}\"\n", text(&ran)),
        0o644,
    );
    let (bin, other) = (fish.home.join(".oneiron/bin"), fish.outside("other bin"));
    let decoy = fish.program(&other, "decoy");
    let path = format!("{0}:{1}:/usr/bin:{1}:/bin", text(&other), text(&bin));

    let (code, snippet, warning) = fish.init(None, &path, &["--no-shell-changes"]);
    assert_eq!(
        (
            code,
            warning.lines().count(),
            warning.contains(text(&decoy))
        ),
        (0, 1, true),
        "{warning}"
    );
    let ours = conf_d.join("oneiron.fish");
    assert!(snippet.starts_with("# oneiron PATH\n") && !ours.exists());
    assert_eq!(fish.init(None, &path, &[]).1, format!("{}\n", text(&ours)));
    assert_eq!(fs::read_to_string(&ours).unwrap(), snippet);
    assert!(!bin.exists() && !ran.exists());

    let engine = fish.program(&bin, "first");
    let on_path = format!("{}:{}:/usr/bin:/bin", text(&bin), text(&other));
    assert_eq!(
        fish.runs(None, &path, ASKS),
        [text(&engine), "first", &on_path]
    );
    assert!(ran.exists());

    write(&ours, &snippet, 0o640);
    assert_eq!(fish.init(None, &on_path, &[]).2, "");
    let tricky = fish
        .home
        .join("a'b \"c\" \\d\\ $HOME (touch x) $(touch y) `touch z` * ? #n ;e");
    let second = fish.program(&tricky.join("bin"), "second");
    assert_eq!(fish.init(None, SYSTEM, &["--to", text(&tricky)]).0, 0);
    assert_eq!(
        (
            mode(&ours),
            fs::read_to_string(&ours)
                .unwrap()
                .matches("# oneiron PATH")
                .count()
        ),
        (0o640, 1)
    );
    assert_eq!(
        fish.runs(None, SYSTEM, ASKS)[..2],
        [text(&second), "second"]
    );
    assert_eq!(fs::read_dir(fish.outside("work")).unwrap().count(), 0);
}

/// Without a fish folder there is nothing to change; the folder XDG_CONFIG_HOME names is used when it is absolute.
#[test]
fn explicit_xdg_absent_fish_absent_conf_d_and_empty_xdg() {
    let fish = Shell::new("fish", "XDG_CONFIG_HOME");
    assert_eq!(
        fish.init(None, SYSTEM, &[]),
        (0, String::new(), String::new())
    );
    assert!(!fish.home.join(".config").exists());
    let xdg = fish.home.join("xdg 'cfg'");
    for folder in [&xdg, &fish.home.join(".config")] {
        fs::create_dir_all(folder.join("fish")).unwrap();
    }
    for (moved, folder) in [
        (text(&xdg), &xdg),
        ("", &fish.home.join(".config")),
        ("../work", &fish.home.join(".config")),
    ] {
        let ours = folder.join("fish/conf.d/oneiron.fish");
        assert_eq!(
            fish.init(Some(moved), SYSTEM, &[]),
            (0, format!("{}\n", text(&ours)), String::new())
        );
        assert!(ours.exists());
    }
}

/// Nothing outside the home is written, and a file that is not the engine's own stays.
#[test]
fn refuses_outside_paths_symlinks_wrong_types_and_unmarked_files() {
    let fish = Shell::new("fish", "XDG_CONFIG_HOME");
    fish.refuses_what_is_not_in_the_home();
    fish.refuses_the_startup_files(
        "fish/conf.d/oneiron.fish",
        &[
            "set -gx MINE 1\n",
            "",
            "# mine\n# oneiron PATH\n",
            "# oneiron PATH helper\n",
        ],
    );
}
