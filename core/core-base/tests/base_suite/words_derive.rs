use core_base::register::Words;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Words)]
#[serde(rename_all = "lowercase")]
#[register("test.lowercase")]
enum Lower {
    PendingReview,
    V2Beta,
    URLHost,
    A,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Words)]
#[serde(expecting = "a test row", rename_all = "snake_case", bound(serialize = ""))]
#[register("test.snake_case")]
enum Snake {
    PendingReview,
    V2Beta,
    URLHost,
    A,
    #[serde(rename = "booking.http_guard", alias = "http_guard")]
    HttpGuard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Words)]
#[serde(rename_all = "kebab-case")]
#[register("test.kebab_case")]
enum Kebab {
    PendingReview,
    V2Beta,
    URLHost,
    A,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Words)]
#[register("test.tier", rename_all = "snake_case")]
enum OwnSpelling {
    Software,
    #[serde(rename = "Hardware")]
    HardwareKey,
    #[register(name = "tier.offline")]
    Offline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Words)]
#[register("test.no_serde", rename_all = "lowercase")]
pub(crate) enum NoSerde {
    Allow,
    #[register(name = "deny.hard")]
    Deny,
}

#[test]
fn the_names_are_serde_rules_spelled_out() {
    fn check<T: Words + Serialize>() {
        for &row in T::ROWS {
            let bytes = rmp_serde::to_vec(&row).unwrap();
            let name = rmp_serde::from_slice::<String>(&bytes).unwrap();
            assert_eq!(row.name(), name);
            assert_eq!(row.as_name().as_str(), name);
            assert!(T::named(&name) == Some(row));
        }
    }
    check::<Lower>();
    check::<Snake>();
    check::<Kebab>();
    assert_eq!(Snake::named("pending_review"), Some(Snake::PendingReview));
    assert_eq!(Snake::named("PendingReview"), None);
    assert_eq!(Snake::named("booking.http_guard"), Some(Snake::HttpGuard));
    assert_eq!(Snake::named("http_guard"), None);
}

#[test]
fn rows_are_in_declaration_order_and_named_finds_only_a_declared_name() {
    assert_eq!(OwnSpelling::NAME, "test.tier");
    assert_eq!(OwnSpelling::HardwareKey.as_str(), "hardware_key");
    assert_eq!(OwnSpelling::Offline.as_str(), "tier.offline");
    assert_eq!(NoSerde::NAME, "test.no_serde");
    assert_eq!(NoSerde::ROWS, &[NoSerde::Allow, NoSerde::Deny]);
    assert_eq!(NoSerde::named("allow"), Some(NoSerde::Allow));
    assert_eq!(NoSerde::named("deny.hard"), Some(NoSerde::Deny));
    for unknown in ["Deny", "Allow", "ALLOW", "", " allow", "allow "] {
        assert_eq!(NoSerde::named(unknown), None, "{unknown:?}");
    }
}
