use super::{label, moment, money, whole};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;

const ANY: Purpose = Purpose::new("compute.test.v1");

fn id(text: &str) -> Id {
    Id::of(ANY, &[text.as_bytes()])
}

#[test]
fn labels_fit_every_provider_and_tell_creates_and_accounts_apart() {
    let fits = |label: &str| {
        label.len() <= 63
            && label.starts_with(|c: char| c.is_ascii_lowercase())
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    };
    let (one, other) = (label::key_label(&id("one")), label::key_label(&id("other")));
    assert!(fits(&one) && fits(&other) && one != other, "{one} {other}");
    let tag = |scope: &str, account: &str| label::vault_tag(&id(scope), &id(account));
    assert!(fits(&tag("vault", "org-a")));
    assert_ne!(tag("vault", "org-a"), tag("vault", "org-b"));
    assert_ne!(tag("vault", "org-a"), tag("other", "org-a"));
    // Nothing that looks for the labels of an older pack finds these.
    assert!(![label::VAULT, label::LEASE].contains(&"oneiron-key"));
}

#[test]
fn a_plain_label_is_always_one_a_provider_takes() {
    assert_eq!(label::plain("Nightly Build #7!"), "nightly-build-7");
    assert_eq!(label::plain("7 / 9"), "x");
    assert_eq!(label::plain(""), "x");
    let long = label::plain(&"a-".repeat(80));
    assert!(long.len() <= 63 && !long.ends_with('-'));
}

#[test]
fn a_charge_is_rounded_up_a_balance_down_and_neither_wraps() {
    assert_eq!(money::mul_div_up(10, 1, 3), Some(4));
    assert_eq!(money::mul_div_down(10, 1, 3), Some(3));
    assert_eq!(money::mul_div_up(1, 1, 0), None);
    assert_eq!(
        money::mul_div_up(u64::MAX, u64::MAX, u64::MAX),
        Some(u64::MAX)
    );
    assert_eq!(money::mul_div_up(u64::MAX, 2, 1), None);
    assert_eq!(money::sum([u64::MAX, 1]), None);
    assert_eq!(money::sum([1, 2, 3]), Some(6));
    // One second, billed by the minute, at 60 an hour.
    assert_eq!(money::for_time(60, 1_000, 60_000, 0), Some(1));
    assert_eq!(money::for_time(60, 1_000, 60_000, 600_000), Some(10));
    assert_eq!(money::for_time(60, u64::MAX, 60_000, 0), None);
}

#[test]
fn a_decimal_amount_is_read_whole_or_not_at_all() {
    assert_eq!(money::decimal_up("12.3456781", 6), Some(12_345_679));
    assert_eq!(money::decimal_down("12.3456789", 6), Some(12_345_678));
    assert_eq!(money::decimal_up("12.3456780", 6), Some(12_345_678));
    assert_eq!(money::decimal_up("0.5", 6), Some(500_000));
    assert_eq!(money::decimal_up("7", 2), Some(700));
    for no_amount in [
        "",
        ".5",
        "5.",
        "-1",
        "+1",
        "1e3",
        " 1",
        "1,5",
        "99999999999999999999",
    ] {
        assert_eq!(money::decimal_up(no_amount, 6), None, "{no_amount}");
    }
}

#[test]
fn moments_are_read_with_their_offset_and_spans_never_wrap() {
    let at = moment::read("2026-12-31T23:59:59.5+09:00").expect("a moment");
    assert_eq!(
        moment::write(at).as_deref(),
        Some("2026-12-31T14:59:59.500Z")
    );
    assert_eq!(moment::read(&moment::write(at).expect("a text")), Some(at));
    for none in [
        "2026-12-31T23:59:59",
        "1969-12-31T23:59:59Z",
        "yesterday",
        "",
    ] {
        assert_eq!(moment::read(none), None, "{none}");
    }
    assert_eq!(moment::write(Moment(u64::MAX)), None);
    assert_eq!(moment::after(Moment(u64::MAX), 1), None);
    assert_eq!(moment::before(Moment(0), 1), None);
    assert_eq!(moment::between(Moment(5), Moment(4)), None);
    assert_eq!(moment::from_seconds(u64::MAX), None);
    assert_eq!(moment::seconds_up(1_001), 2);
}

#[test]
fn a_mount_path_has_one_spelling_and_leaves_the_system_alone() {
    for path in ["/work", "/data/models-v1", "/mnt/a_b/c.d"] {
        assert_eq!(whole::guest_path(path), Some(path));
    }
    for path in [
        "",
        "/",
        "work",
        "/work/",
        "//work",
        "/work//x",
        "/work/../etc",
        "/./work",
        "/etc/x",
        "/proc",
        "/a b",
        "/a\n",
        "/a$HOME",
        "/é",
    ] {
        assert_eq!(whole::guest_path(path), None, "{path:?}");
    }
    assert!(whole::paths_overlap("/a", "/a/b") && whole::paths_overlap("/a/b", "/a"));
    assert!(whole::paths_overlap("/a", "/a") && !whole::paths_overlap("/a", "/ab"));
}

#[test]
fn an_id_from_outside_is_one_segment_of_a_path() {
    assert_eq!(whole::resource_id("i-0a_b.c", 64), Some("i-0a_b.c"));
    for id in ["", ".", "..", "a/b", "a?b", "a%2f", "a b", "aaaaa"] {
        assert_eq!(whole::resource_id(id, 4), None, "{id:?}");
    }
    assert_eq!(whole::text("a b", 3), Some("a b"));
    assert!(
        whole::text("a\u{7}", 9).is_none()
            && whole::text("", 9).is_none()
            && whole::text("abcd", 3).is_none()
    );
}
