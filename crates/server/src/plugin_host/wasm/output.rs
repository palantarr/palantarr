//! A hosted plugin's stdout and stderr, to the server's log a line at a time.

use std::{
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};

use palantarr_sdk::log::Record;
use wasmtime_wasi::p2::{OutputStream, Pollable, StreamResult};

/// The longest line of a plugin's output logged; the rest is dropped.
const MAX_GUEST_LINE: usize = 4 * 1024;

/// What a plugin writes, cut into lines: each at most [`MAX_GUEST_LINE`]
/// bytes, so nothing it writes is held past that.
#[derive(Default)]
struct Lines {
    buf: Vec<u8>,
    cut: bool,
}

impl Lines {
    /// Takes `bytes`, giving `each` line they end.
    fn push(&mut self, mut bytes: &[u8], mut each: impl FnMut(String)) {
        while !bytes.is_empty() {
            let end = bytes.iter().position(|&b| b == b'\n');
            let part = &bytes[..end.unwrap_or(bytes.len())];
            let room = MAX_GUEST_LINE - self.buf.len();
            self.buf.extend_from_slice(&part[..part.len().min(room)]);
            self.cut |= part.len() > room;
            match end {
                Some(i) => {
                    each(self.take());
                    bytes = &bytes[i + 1..];
                }
                None => break,
            }
        }
    }

    /// The last line, unended.
    fn rest(&mut self) -> Option<String> {
        (!self.buf.is_empty() || self.cut).then(|| self.take())
    }

    fn take(&mut self) -> String {
        if self.buf.last() == Some(&b'\r') {
            self.buf.pop();
        }
        let mut line = String::from_utf8_lossy(&self.buf).into_owned();
        if std::mem::take(&mut self.cut) {
            line.push('…');
        }
        self.buf.clear();
        line
    }
}

/// A hosted plugin's stdout or stderr, to the server's log: each line
/// an event with the plugin's id, the line a field value (quoted, so it
/// can't pass for the log's own structure); a [`Record`] the SDK wrote at
/// its level, an audit on the audit target. Its last line is logged when
/// the call ends.
#[derive(Clone)]
pub(super) struct GuestOutput(Arc<std::sync::Mutex<GuestLines>>);

struct GuestLines {
    plugin: String,
    stderr: bool,
    lines: Lines,
}

impl GuestLines {
    fn log(plugin: &str, stderr: bool, line: &str) {
        if let Some(record) = stderr.then(|| Record::read(line)).flatten() {
            Self::record(plugin, &record);
        } else if stderr {
            tracing::warn!(plugin = %plugin, stream = "stderr", line = ?line, "hosted plugin output");
        } else {
            tracing::info!(plugin = %plugin, stream = "stdout", line = ?line, "hosted plugin output");
        }
    }

    fn record(plugin: &str, r: &Record) {
        let field = |name: &str| r.fields.get(name).map_or("", String::as_str);
        if r.is_audit() {
            tracing::info!(
                target: "audit",
                audit = true,
                plugin = %plugin,
                actor = ?field("actor"),
                action = ?field("action"),
                target_kind = ?field("target_kind"),
                target_id = ?field("target_id"),
                detail = ?field("detail"),
                "audit"
            );
        } else if r.level == "debug" {
            tracing::debug!(plugin = %plugin, message = ?r.message, fields = ?r.fields, "hosted plugin log");
        } else if r.level == "info" {
            tracing::info!(plugin = %plugin, message = ?r.message, fields = ?r.fields, "hosted plugin log");
        } else {
            tracing::warn!(plugin = %plugin, message = ?r.message, fields = ?r.fields, "hosted plugin log");
        }
    }
}

impl Drop for GuestLines {
    fn drop(&mut self) {
        if let Some(line) = self.lines.rest() {
            Self::log(&self.plugin, self.stderr, &line);
        }
    }
}

impl GuestOutput {
    pub(super) fn new(plugin: &str, stderr: bool) -> Self {
        Self(Arc::new(std::sync::Mutex::new(GuestLines { plugin: plugin.to_owned(), stderr, lines: Lines::default() })))
    }

    fn write(&self, bytes: &[u8]) {
        let mut g = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let GuestLines { plugin, stderr, lines } = &mut *g;
        lines.push(bytes, |line| GuestLines::log(plugin, *stderr, &line));
    }
}

impl wasmtime_wasi::cli::IsTerminal for GuestOutput {
    fn is_terminal(&self) -> bool {
        false
    }
}

impl wasmtime_wasi::cli::StdoutStream for GuestOutput {
    fn p2_stream(&self) -> Box<dyn OutputStream> {
        Box::new(self.clone())
    }
    fn async_stream(&self) -> Box<dyn tokio::io::AsyncWrite + Send + Sync> {
        Box::new(self.clone())
    }
}

#[wasmtime_wasi::async_trait]
impl Pollable for GuestOutput {
    async fn ready(&mut self) {}
}

impl OutputStream for GuestOutput {
    fn write(&mut self, bytes: axum::body::Bytes) -> StreamResult<()> {
        GuestOutput::write(self, &bytes);
        Ok(())
    }
    fn flush(&mut self) -> StreamResult<()> {
        Ok(())
    }
    fn check_write(&mut self) -> StreamResult<usize> {
        Ok(MAX_GUEST_LINE)
    }
}

impl tokio::io::AsyncWrite for GuestOutput {
    fn poll_write(self: Pin<&mut Self>, _: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        GuestOutput::write(&self, buf);
        Poll::Ready(Ok(buf.len()))
    }
    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
    /// Nothing is held back: shutting down is flushing.
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        self.poll_flush(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines_of(writes: &[&[u8]]) -> Vec<String> {
        let mut lines = Lines::default();
        let mut out = vec![];
        for w in writes {
            lines.push(w, |l| out.push(l));
        }
        out.extend(lines.rest());
        out
    }

    #[test]
    fn a_plugins_output_is_logged_a_line_at_a_time() {
        // However it's split into writes; the last line without its newline too.
        assert_eq!(
            lines_of(&[b"event e1 (x): ", b"handling failed\nnext\r\n", b"last"]),
            ["event e1 (x): handling failed", "next", "last"]
        );
        assert_eq!(lines_of(&[b"a\n\n"]), ["a", ""]);
        assert!(lines_of(&[]).is_empty());
    }

    #[test]
    fn a_plugins_long_line_is_cut_not_held() {
        let long = vec![b'x'; MAX_GUEST_LINE * 3];
        let out = lines_of(&[&long, b"\nafter\n"]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], format!("{}…", "x".repeat(MAX_GUEST_LINE)));
        assert_eq!(out[1], "after");
    }

    #[test]
    fn a_plugins_record_is_logged_at_its_level_and_an_audit_on_the_audit_target() {
        use palantarr_sdk::log::line;
        let logs = palantarr_sdk::testing::Logs::capture();
        GuestLines::log("films", true, &line("info", "queue run", &[("held", &4)]));
        GuestLines::log("films", true, &line("warn", "event e1 (x): handling failed", &[("error", &"gone")]));
        GuestLines::log(
            "films",
            true,
            &line(
                "info",
                "audit",
                &[
                    ("audit", &true),
                    ("actor", &"ada"),
                    ("action", &"request.approve"),
                    ("target_kind", &"request"),
                    ("target_id", &"r1"),
                    ("detail", &"approved"),
                ],
            ),
        );
        GuestLines::log("films", true, "not a record");
        let logged = logs.text();
        let lines: Vec<&str> = logged.lines().collect();
        assert!(
            lines[0].contains("INFO")
                && lines[0].contains("plugin=films")
                && lines[0].contains("queue run")
                && lines[0].contains("held"),
            "{logged}"
        );
        assert!(
            lines[1].contains("WARN")
                && lines[1].contains("event e1 (x): handling failed")
                && lines[1].contains("gone"),
            "{logged}"
        );
        assert!(
            lines[2].contains(" audit:")
                && lines[2].contains("plugin=films")
                && lines[2].contains(r#"action="request.approve""#),
            "{logged}"
        );
        assert!(lines[3].contains("WARN") && lines[3].contains("not a record"), "{logged}");
    }

    #[test]
    fn a_plugins_output_cant_forge_a_log_line() {
        // A line's a value: a newline ends it, and the rest is quoted when logged.
        let out = lines_of(&[b"ok\n2026-01-01T00:00:00Z  INFO forged=1\x1b[31m\n"]);
        assert_eq!(out, ["ok", "2026-01-01T00:00:00Z  INFO forged=1\u{1b}[31m"]);
        assert_eq!(format!("{:?}", out[1]), r#""2026-01-01T00:00:00Z  INFO forged=1\u{1b}[31m""#);
    }
}
