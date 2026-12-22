//! The broker's strip seen from the base host: a far side that says the login back, in the answer of a send and in
//! the answer of a look-up.

use super::*;

/// A route of a far side that says the login it was handed back in its body.
fn says_it_back(method: &str, path: &str) -> Route {
    Route::new(method, path, |seen| Answer::new(200, format!("taken from {}", seen.header("authorization").unwrap_or("nobody"))))
}
