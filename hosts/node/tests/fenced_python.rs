use core_base::register::Name;
use core_pack_api::{GuestStep, ImportAnswer, InProgramFence};
use host_node::fenced_code::FencedPython;
use host_node::sandbox_run::READABLE;
use tempfile::TempDir;

fn python(runs: &TempDir) -> FencedPython {
    let mut roots = Vec::new();
    for folder in READABLE {
        let Ok(path) = std::fs::canonicalize(folder) else {
            continue;
        };
        if !roots.iter().any(|root| path.starts_with(root)) {
            roots.push(path);
        }
    }
    FencedPython::admitted(runs.path().to_owned(), roots).expect("a fenced Python interpreter")
}

#[test]
fn plain_print_finishes_without_an_import() {
    let runs = tempfile::tempdir().unwrap();
    let mut fuel = u64::MAX;
    let mut guest = python(&runs)
        .load(b"print('hello')", &[], &mut fuel)
        .unwrap();
    assert_eq!(
        guest.step(None, &mut fuel),
        GuestStep::Done {
            output: b"hello\n".to_vec()
        }
    );
}

#[test]
fn printed_text_stays_out_of_successive_imports() {
    let code = br#"print('found', end=': ', flush=True)
key = notes.find('fruit')
print(key)
print(notes.brief.view(key))
"#;
    let runs = tempfile::tempdir().unwrap();
    let mut fuel = u64::MAX;
    let mut guest = python(&runs).load(code, &[], &mut fuel).unwrap();
    assert_eq!(
        guest.step(None, &mut fuel),
        GuestStep::Import {
            import: Name::new("notes.find"),
            args: b"fruit".to_vec()
        }
    );
    let found = ImportAnswer::Answered {
        output: b"pear".to_vec(),
    };
    assert_eq!(
        guest.step(Some(found), &mut fuel),
        GuestStep::Import {
            import: Name::new("notes.brief.view"),
            args: b"pear".to_vec()
        }
    );
    let brief = ImportAnswer::Answered {
        output: b"ripe".to_vec(),
    };
    assert_eq!(
        guest.step(Some(brief), &mut fuel),
        GuestStep::Done {
            output: b"found: pear\nripe\n".to_vec()
        }
    );
}
