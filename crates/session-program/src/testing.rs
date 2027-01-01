//! For tests of a plugin whose sessions show a program: the program's end,
//! its player's, and a program that says what it's told.

use std::{path::Path, time::Duration};

use palantarr_sdk::{
    BrokerAnswer, BrokerResponse, FromPlayer, FromPlugin, Item, ItemFile, ItemRef, SessionSize,
    runtime::{SessionOut, SessionPlayer, SessionStream},
    testing::FakeServer,
};
use serde_json::json;
use tokio::{
    io::{
        AsyncBufReadExt as _, AsyncWriteExt as _, BufReader, DuplexStream, Lines, ReadHalf, WriteHalf, duplex, split,
    },
    process::Child,
};

use crate::{
    process::{self, Folder},
    wire::End,
};

/// A program's words, as it sends them.
const WORDS: u8 = 3;

/// A message as a program sends it.
pub fn message(kind: u8, time: u64, data: &[u8]) -> Vec<u8> {
    let size = u32::try_from(data.len()).expect("a short message").to_be_bytes();
    [&[kind, 1, 0, 0][..], &time.to_be_bytes(), &size, data].concat()
}

/// `line` as a program says it.
pub fn words(line: &str) -> Vec<u8> {
    message(WORDS, 0, line.as_bytes())
}

/// A program's end, which the test is.
pub struct Program {
    pub heard: Lines<BufReader<ReadHalf<DuplexStream>>>,
    says: WriteHalf<DuplexStream>,
}

impl Program {
    /// It, and the plugin's end: its stdout and its stdin.
    pub fn new() -> (Self, ReadHalf<DuplexStream>, WriteHalf<DuplexStream>) {
        let (ours, theirs) = duplex(64 * 1024);
        let ((stdout, stdin), (heard, says)) = (split(ours), split(theirs));
        (Program { heard: BufReader::new(heard).lines(), says }, stdout, stdin)
    }

    pub async fn say(&mut self, kind: u8, time: u64, data: &[u8]) {
        self.says.write_all(&message(kind, time, data)).await.expect("it's read");
    }

    pub async fn words(&mut self, line: &str) {
        self.say(WORDS, 0, line.as_bytes()).await;
    }

    /// The next command it's given.
    pub async fn heard(&mut self) -> String {
        self.heard.next_line().await.expect("text").expect("still open")
    }
}

/// A stream of a player that takes these, which `show` shows a session on.
pub async fn opened(show: impl FnOnce(SessionPlayer), pictures: &[&str], sounds: &[&str]) -> SessionStream {
    let (stream, player) = SessionStream::new();
    show(player);
    let of = |l: &[&str]| l.iter().map(|c| (*c).to_owned()).collect();
    let size = SessionSize { width: 1920, height: 1080 };
    let hello = FromPlayer::Hello { pictures: of(pictures), sounds: of(sounds), size };
    stream.from_player.send(hello).await.expect("it's shown");
    stream
}

/// What the player is given next.
pub async fn next(stream: &mut SessionStream) -> SessionOut {
    stream.to_player.recv().await.expect("still open")
}

/// How a session ended, once `ended` says.
pub async fn end(ended: impl Fn() -> Option<End>) -> End {
    let end = async {
        loop {
            if let Some(end) = ended() {
                return end;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    palantarr_sdk::testing::comes("its end", end).await
}

/// A program that says `bytes` and stops.
pub fn saying(bytes: &[u8], folder: &Folder) -> std::io::Result<Child> {
    std::fs::write(folder.path().join("said"), bytes)?;
    let (program, args) = if cfg!(windows) { ("cmd", &["/c", "type", "said"][..]) } else { ("cat", &["said"][..]) };
    process::start(process::bare(program).args(args), folder)
}

/// One that says nothing until its stdin closes.
pub fn silent(folder: &Folder) -> std::io::Result<Child> {
    let (program, args) = if cfg!(windows) { ("findstr", &["x"][..]) } else { ("sh", &["-c", "cat >/dev/null"][..]) };
    process::start(process::bare(program).args(args), folder)
}

/// Title `t1`, "Alpha", whose plugin tells `server` it's `files`.
pub fn title_of(server: &FakeServer, files: &[&str]) -> FromPlugin<ItemRef> {
    let files = files.iter().map(|f| ItemFile::new(*f, None)).collect();
    let item = json!(Item { title: "Alpha".into(), files, ..Default::default() });
    server.answer_broker(move |_| {
        let answer = BrokerAnswer { plugin: "shelf".into(), payload: item.clone() };
        Ok(BrokerResponse { answers: vec![answer], ..Default::default() })
    });
    FromPlugin { plugin: "shelf".into(), item: ItemRef::new("tape", "t1") }
}

/// `file` in `root`, of `bytes`, with its folders.
pub fn put(root: &Path, file: &str, bytes: &[u8]) {
    let at = root.join(file);
    std::fs::create_dir_all(at.parent().expect("a file in it")).expect("its folders");
    std::fs::write(at, bytes).expect("written");
}
