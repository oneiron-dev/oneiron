//! Two machines of one vault, each served by the program itself ([`Home`]): the first, where the vault was made, and a
//! second that joined it as an Owner joins a machine of his, at the level every joining machine starts with. The link
//! between them is cut and mended by the test:
//!
//! ```text
//! let pair = Joined::with(&["notes"]);
//! let mia = pair.member("mia");
//! pair.cut();
//! pair.second.by(&mia, "notes.create", note("observation", "Glaze", "The blue one runs.", &[]));
//! pair.mend();
//! ```

use crate::output_of;
use crate::program::{Home, Seat, fed, output, said, text, wait_for};
use host_node::door;
use serde_json::{Value, json};
use std::os::unix::fs::symlink;

/// Where a machine finds the other one's door, in its own folder: a symlink while the link is up, nothing while it is
/// cut. The program goes there anew for every hand-over and every fetch.
const OTHER: &str = "other-machine";

pub struct Joined {
    /// The machine the vault was made on: its home.
    pub first: Home,
    /// The machine that joined.
    pub second: Home,
}

impl Joined {
    /// A vault with these packs installed and a second machine in it, the link between the two up.
    pub fn with(packs: &[&str]) -> Joined {
        let (first, second) = (Home::with(packs), Home::unmade(&[]));
        let mut make = second.program();
        make.arg("make").arg(second.machine.data());
        said(output_of(make.arg(second.machine.keys()).arg("--joining")));
        let mut pair = Joined { first, second };
        pair.mend();
        let home = pair.first.status["machine"].clone();
        finds(&mut pair.second, &home);
        pair.second.open();

        // The Owner shows a link at the first machine, the second answers it, and he takes the answer in at the first.
        let whole = json!({
            "reach": "Vault",
            "answer": {"owner": pair.first.first_person(), "class": "Yours"},
            "temporary": null,
        });
        let link = pair
            .first
            .owner_act(&Value::Null, "machine.show_link", whole);
        let mut answers = pair.second.program();
        let answer = fed(
            answers.args(["pair", "answer"]),
            link.to_string().as_bytes(),
        );
        let answer: Value = serde_json::from_str(&said(answer)).expect("the answer to the link");
        let redeem = json!({
            "verb": "machine.redeem", "args_raw": answer["output_raw"], "call": door::fresh_name(),
        });
        output(pair.first.ask("call", redeem));

        finds(&mut pair.first, &answer["machine"]);
        pair.first.restart();
        pair.second.status = wait_for("the second machine to join", || {
            let status = pair.second.ask("status", json!({}))["result"].take();
            (status["joined"] == true).then_some(status)
        });
        pair.second.place = pair.first.place.clone();
        pair
    }

    /// No byte passes between the two machines from now on.
    pub fn cut(&self) {
        for home in [&self.first, &self.second] {
            std::fs::remove_file(home.file(OTHER)).expect("the link was up");
        }
    }

    /// The link is up.
    pub fn mend(&self) {
        for (home, other) in [(&self.first, &self.second), (&self.second, &self.first)] {
            symlink(&other.door, home.file(OTHER)).expect("the link was cut");
        }
    }

    /// A person let in at the first machine, a member of the home's world with a key of their own, once the second
    /// machine answers them too.
    pub fn member(&self, label: &str) -> Seat {
        let person = self.first.person(label);
        self.first.member(&person);
        let place = &self.second.place;
        wait_for("the second machine to know them", || {
            let rooms = self
                .second
                .call_as(&person, place, "scope.read_rooms", Value::Null);
            (rooms["result"]["answer"] == "done").then_some(())
        });
        person
    }

    /// Waits until the second machine names to `who`, among what there is, the thing of this title, opened there or not.
    /// What the first machine wrote before it is there too.
    pub fn named(&self, who: &Seat, title: &str) {
        wait_for(title, || {
            let index = self.second.by(who, "replica.thin_index", json!({}));
            let items = index["items"].as_array().expect("a list of what there is");
            items
                .iter()
                .any(|item| item["title"] == title)
                .then_some(())
        });
    }
}

/// From its next start on, this machine's program finds the other machine's door by the link.
fn finds(home: &mut Home, other: &Value) {
    let path = format!("{}={}", text(other), home.file(OTHER).display());
    home.flags = vec!["--peer".into(), path];
}
