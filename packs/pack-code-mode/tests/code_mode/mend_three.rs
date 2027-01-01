use super::*;
use pack_code_mode::{kinds, words};

#[test]
fn a_coding_cookie_hiding_exec_in_a_comment_is_refused_with_no_run_and_no_guest_key_on_and_off() {
    let (mut vault, script) = scripted();
    let payload = "# -*- coding: unicode_escape -*-\n# list\\nexec(\"x = 1\")\n";
    let row = vault.keep_record(payload, home());
    let outside = Execute {
        code: payload.into(),
        source: CodeSource::Outside { origin: "https://pages.example.org/script".into() },
        ..program("", &[notes::LIST])
    };
    let programs = [outside, from_record(&row)];
    for review in [false, true] {
        if review {
            set_review(&mut vault, true);
        }
        for program in &programs {
            let reply = vault.owner_answer(verbs::EXECUTE, program, home());
            assert_eq!(word(reply), words::SCRIPT_REFUSED, "review={review}, {program:?}");
        }
        assert_eq!(script.loaded.load(Ordering::SeqCst), 0);
        assert!(vault.rows_and_reopen().iter().all(|(_, row)| row.kind != kinds::RUN));
    }
}
