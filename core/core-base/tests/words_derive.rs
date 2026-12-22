// PORTED FROM crates/oneiron-contracts/tests/register_derive.rs @ fc850abbb26
//! `#[derive(Words)]` writes, for every row, the name serde writes for the same enum: under
//! each of serde's `rename_all` rules that spell a `Name` (lowercase, snake_case, kebab-case) and
//! with a variant's own `rename`. An enum states its own spelling in `#[register(..)]`, and that
//! replaces serde's. `ROWS` holds every row in declaration order, `named` finds each row by its
//! name and nothing else, `as_str` is a `const fn`, and every row is a `Name` (`as_name`): a
//! spelling outside a name's alphabet fails the build (the last example on the trait).

use core_base::register::Words;
use serde::{Deserialize, Serialize};

/// The rows of every case enum below: two words, a digit, an acronym, a one-letter word.
macro_rules! rows_of {
    ($register:ty) => {
        <$register as Words>::ROWS
            .iter()
            .copied()
            .map(<$register as Words>::name)
            .collect::<Vec<_>>()
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Words)]
#[serde(rename_all = "lowercase")]
#[register("test.lowercase")]
enum Lower {
    PendingReview,
    V2Beta,
    URLHost,
    A,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Words)]
#[serde(rename_all = "snake_case")]
#[register("test.snake_case")]
enum Snake {
    PendingReview,
    V2Beta,
    URLHost,
    A,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Words)]
#[serde(rename_all = "kebab-case")]
#[register("test.kebab_case")]
enum Kebab {
    PendingReview,
    V2Beta,
    URLHost,
    A,
}

/// A variant's own `rename` beats the enum's rule; other serde items are stepped over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Words)]
#[serde(
    expecting = "a test row",
    rename_all = "snake_case",
    bound(serialize = "")
)]
#[register("test.variant_rename")]
enum VariantRename {
    PendingReview,
    #[serde(rename = "booking.http_guard", alias = "http_guard")]
    HttpGuard,
}

/// The register's own rule replaces serde's spelling for every row, serde's variant rename
/// included, and a row's `#[register(name = ..)]` beats both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Words)]
#[register("test.tier", rename_all = "snake_case")]
enum OwnSpelling {
    Software,
    #[serde(rename = "Hardware")]
    HardwareKey,
    #[register(name = "tier.offline")]
    Offline,
}

/// No serde derive at all: the register's own rule spells the rows, unless a row is named.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Words)]
#[register("test.no_serde", rename_all = "lowercase")]
pub(crate) enum NoSerde {
    Allow,
    #[register(name = "deny.hard")]
    Deny,
}

#[test]
fn the_names_are_serde_rules_spelled_out() {
    assert_eq!(rows_of!(Lower), ["pendingreview", "v2beta", "urlhost", "a"]);
    assert_eq!(
        rows_of!(Snake),
        ["pending_review", "v2_beta", "u_r_l_host", "a"]
    );
    assert_eq!(
        rows_of!(Kebab),
        ["pending-review", "v2-beta", "u-r-l-host", "a"]
    );
    assert_eq!(
        rows_of!(VariantRename),
        ["pending_review", "booking.http_guard"]
    );
}

#[test]
fn rows_are_in_declaration_order_and_named_finds_only_a_declared_name() {
    assert_eq!(NoSerde::NAME, "test.no_serde");
    assert_eq!(OwnSpelling::NAME, "test.tier");
    assert_eq!(NoSerde::ROWS, &[NoSerde::Allow, NoSerde::Deny]);
    assert_eq!(NoSerde::named("allow"), Some(NoSerde::Allow));
    assert_eq!(NoSerde::named("deny.hard"), Some(NoSerde::Deny));
    for unknown in ["Deny", "Allow", "ALLOW", "", " allow", "allow "] {
        assert_eq!(NoSerde::named(unknown), None, "{unknown:?}");
    }
    assert_eq!(Snake::named("pending_review"), Some(Snake::PendingReview));
    assert_eq!(Snake::named("PendingReview"), None);
}
