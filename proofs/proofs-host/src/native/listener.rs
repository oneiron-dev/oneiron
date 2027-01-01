//! Tests can unlink the door mid-request, so shutdown cannot depend on reconnecting to the socket.

use std::io::ErrorKind;
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub(super) struct Listener {
    stop: mpsc::Sender<()>,
    worker: Option<JoinHandle<()>>,
}

impl Listener {
    pub(super) fn bind(at: &Path, serve: impl Fn(&UnixStream) + Send + Sync + 'static) -> Self {
        let listener = UnixListener::bind(at).expect("the door opens");
        listener.set_nonblocking(true).unwrap();
        let (stop, done) = mpsc::channel();
        let worker = thread::spawn(move || {
            let serve = &serve;
            thread::scope(|scope| {
                let mut peers = Vec::new();
                while done.try_recv() == Err(TryRecvError::Empty) {
                    let peer = match listener.accept() {
                        Ok((peer, _)) => peer,
                        Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                        Err(error) if error.kind() == ErrorKind::WouldBlock => {
                            if done.recv_timeout(Duration::from_millis(1))
                                != Err(RecvTimeoutError::Timeout)
                            {
                                break;
                            }
                            continue;
                        }
                        Err(error) => panic!("accept test door connection: {error}"),
                    };
                    peer.set_nonblocking(false).unwrap();
                    let peer = Arc::new(peer);
                    peers.push(Arc::downgrade(&peer));
                    scope.spawn(move || serve(&peer));
                }
                // Wake blocked readers before joining, without holding completed peers open.
                for peer in peers.into_iter().filter_map(|peer| peer.upgrade()) {
                    let _ = peer.shutdown(Shutdown::Both);
                }
            });
        });
        Self {
            stop,
            worker: Some(worker),
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Err(error) = self.worker.take().expect("only dropped once").join()
            && !thread::panicking()
        {
            std::panic::resume_unwind(error);
        }
    }
}
