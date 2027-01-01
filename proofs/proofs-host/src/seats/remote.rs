//! A model request waits for the test's next answer. The two native harnesses
//! speak different model protocols but share the same HTTP transport.

use proofs_outside_service::{Answer, Route, Seen, Service};
use serde_json::Value;
use std::fmt::Write;
use std::sync::mpsc::{self, Receiver, Sender};

pub(super) struct Remote<T> {
    // Disconnect the answer channel before the service joins its request thread.
    pub(super) says: Sender<Answer>,
    pub(super) asks: Receiver<T>,
    pub(super) service: Service,
}

impl<T: Send + 'static> Remote<T> {
    pub(super) fn start(path: &str, read: fn(&Seen) -> Result<T, Answer>, silent: Answer) -> Self {
        let (heard, asks) = mpsc::channel();
        let (says, answers) = mpsc::channel();
        let route = Route::new("POST", path, move |seen| {
            let request = match read(seen) {
                Ok(request) => request,
                Err(answer) => return answer,
            };
            if heard.send(request).is_err() {
                return silent.clone();
            }
            answers.recv().unwrap_or_else(|_| silent.clone())
        });
        Self {
            says,
            asks,
            service: Service::start(vec![route]),
        }
    }
}

pub(super) fn stream(events: impl IntoIterator<Item = Value>, tail: &str) -> Answer {
    let mut body = String::new();
    for event in events {
        write!(body, "data: {event}\n\n").expect("write to a String");
    }
    body.push_str(tail);
    Answer::as_written(format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    ))
}
