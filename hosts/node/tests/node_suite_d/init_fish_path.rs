//! `<program> host init fish` puts the engine's folder first on the PATH of a person's fish, in one file of its own.

use crate::shell::{SYSTEM, Shell, text, write};
use std::fs;

const ASKS: &str =
    "printf '%s\\n' (command -s oneiron); oneiron; printf '%s\\n' (string join : -- $PATH)";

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
    let file = conf_d.join("oneiron.fish");
    fish.check_path(&file, ASKS, None, "", 0o640);
    let managed = fish.init(None, SYSTEM, &["--no-shell-changes"]).1;
    for old in [
        "# oneiron PATH\nold\n",
        "# oneiron PATH",
        "# oneiron PATH\r\nold\r\n",
    ] {
        write(&file, old, 0o640);
        assert_eq!(fish.init(None, SYSTEM, &[]).0, 0);
        assert_eq!(fs::read_to_string(&file).unwrap(), managed);
    }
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
            "\n# oneiron PATH\n",
            " # oneiron PATH\n",
            "# oneiron PATH \n",
            "# oneiron path\n",
            "# mine\n# oneiron PATH\n",
            "# oneiron PATH helper\n",
        ],
    );
}
