//! What a program says (`c/wire.h`).

use palantarr_sdk::{SessionFrame, SessionSize, ToPlayer};
use tokio::io::{AsyncRead, AsyncReadExt as _};

const HEADER_BYTES: usize = 16;
/// The largest message taken: a picture at its largest is far smaller.
const DATA_MAX: u32 = 32 * 1024 * 1024;

/// A message of a program's; `Own`, words only its plugin knows.
#[derive(Clone, Debug, PartialEq)]
pub enum Said<Own> {
    Frame(SessionFrame),
    /// What its pictures or its sound are from now on.
    Codec(ToPlayer),
    Own(Own),
    Ended(End),
}

/// How a session ended, in words for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct End {
    pub message: String,
    pub failed: bool,
    pub retry: bool,
}

impl End {
    pub fn failed(message: impl Into<String>) -> Self {
        End { message: message.into(), failed: true, retry: true }
    }

    /// Failed, and opening it again can't go better.
    pub fn refused(message: impl Into<String>) -> Self {
        End { message: message.into(), failed: true, retry: false }
    }

    /// As it should.
    pub fn over(message: impl Into<String>) -> Self {
        End { message: message.into(), failed: false, retry: true }
    }
}

/// Reads `into` full; none when the program has closed its end, or its words
/// can't be read, which is logged.
async fn filled(from: &mut (impl AsyncRead + Unpin), into: &mut [u8]) -> Option<()> {
    match from.read_exact(into).await {
        Ok(_) => Some(()),
        Err(e) => {
            if e.kind() != std::io::ErrorKind::UnexpectedEof {
                tracing::warn!(error = %e, "a program can't be heard any more");
            }
            None
        }
    }
}

/// The next message, `own` reading the plugin's words (none for words it
/// doesn't know, which are left out); none when the program has closed its
/// end, or broken off.
pub async fn next<Own>(from: &mut (impl AsyncRead + Unpin), own: impl Fn(&str) -> Option<Own>) -> Option<Said<Own>> {
    loop {
        let mut header = [0u8; HEADER_BYTES];
        filled(from, &mut header).await?;
        let [kind, alone, _, _, time @ .., s0, s1, s2, s3] = header;
        let size = u32::from_be_bytes([s0, s1, s2, s3]);
        if size > DATA_MAX {
            tracing::warn!(size, "a program said too much at once");
            return None;
        }
        let mut data = vec![0u8; size as usize];
        filled(from, &mut data).await?;
        let time = u64::from_be_bytes(time);
        match kind {
            1 => return Some(Said::Frame(SessionFrame::picture(time, alone & 1 == 1, data))),
            2 => return Some(Said::Frame(SessionFrame::sound(time, data))),
            _ => {
                let line = String::from_utf8_lossy(&data);
                if let Some(said) = words(&line).or_else(|| own(&line).map(Said::Own)) {
                    return Some(said);
                }
            }
        }
    }
}

/// What `line` says of what every program does; none for others.
fn words<Own>(line: &str) -> Option<Said<Own>> {
    let (what, rest) = line.split_once(' ').unwrap_or((line, ""));
    let codec = |of: fn(String, u32, u32) -> Option<ToPlayer>| {
        let mut parts = rest.split(' ');
        let name = parts.next()?.to_owned();
        let (a, b) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
        of(name, a, b).map(Said::Codec)
    };
    match what {
        "ended" => Some(Said::Ended(End::over(rest))),
        "failed" => Some(Said::Ended(End::failed(rest))),
        "picture" => {
            codec(|codec, width, height| Some(ToPlayer::Picture { codec, size: SessionSize { width, height } }))
        }
        "sound" => {
            codec(|codec, rate, channels| Some(ToPlayer::Sound { codec, rate, channels: channels.try_into().ok()? }))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
