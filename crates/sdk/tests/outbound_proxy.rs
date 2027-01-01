#![cfg(feature = "plugin")]

//! A guarded client ignores the environment's proxy: a proxy would resolve
//! the name itself, past the guard. Its own process, as it sets the
//! environment.

use palantarr_sdk::outbound::{Reach, builder};
use tokio::{io::AsyncWriteExt, net::TcpListener};

#[tokio::test]
async fn a_proxy_in_the_environment_is_never_used() {
    let proxy = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", proxy.local_addr().unwrap());
    // SAFETY: this test is alone in its process.
    unsafe {
        for name in ["HTTP_PROXY", "http_proxy", "HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"] {
            std::env::set_var(name, &at);
        }
        std::env::remove_var("NO_PROXY");
        std::env::remove_var("no_proxy");
    }
    let asked = tokio::spawn(async move {
        let (mut s, _) = proxy.accept().await.unwrap();
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n").await;
    });

    // `localhost` isn't public: the guard refuses it, unless a proxy is asked instead.
    let client = builder(Reach::Public).build().unwrap();
    let res = client.get("http://localhost:9/").send().await;
    assert!(res.is_err(), "reached through the proxy: {res:?}");
    assert!(!asked.is_finished(), "the proxy was asked");
    asked.abort();
}
