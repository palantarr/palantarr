//! A server that's put elsewhere behind one address, and calls cut short:
//! for tests of what's lost when either happens.

use std::{
    future::{Future, poll_fn},
    pin::pin,
    sync::{Arc, Mutex},
    task::Poll,
};

use tokio::{net::TcpStream, task::AbortHandle};

use crate::sync::Locked as _;

/// One address, whatever server answers there now.
pub struct Moving {
    url: String,
    now: Arc<Mutex<Now>>,
}

#[derive(Default)]
struct Now {
    /// The host and port of the server there now.
    to: String,
    open: Vec<AbortHandle>,
}

impl Moving {
    pub async fn start() -> Moving {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a loopback port");
        let url = format!("http://{}", listener.local_addr().expect("bound"));
        let now = Arc::new(Mutex::new(Now::default()));
        let shared = now.clone();
        tokio::spawn(async move {
            while let Ok((mut from, _)) = listener.accept().await {
                let mut now = shared.locked();
                let to = now.to.clone();
                let passing = tokio::spawn(async move {
                    if let Ok(mut to) = TcpStream::connect(to).await {
                        let _ = tokio::io::copy_bidirectional(&mut from, &mut to).await;
                    }
                });
                now.open.push(passing.abort_handle());
            }
        });
        Moving { url, now }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// Puts the server at `url` there: what's open to the one before is cut.
    pub fn to(&self, url: &str) {
        let mut now = self.now.locked();
        url.trim_start_matches("http://").clone_into(&mut now.to);
        now.open.drain(..).for_each(|open| open.abort());
    }
}

/// Polls `f` at most `polls` times, then drops it where it is: a call cut
/// off, or the program killed.
pub async fn cut<T>(f: impl Future<Output = T>, mut polls: usize) -> Option<T> {
    let mut f = pin!(f);
    poll_fn(|cx| {
        if polls == 0 {
            return Poll::Ready(None);
        }
        polls -= 1;
        f.as_mut().poll(cx).map(Some)
    })
    .await
}
