//! Usenet for the live tests: an NNTP server built here (`nntp/`, INN),
//! a file posted to it as yEnc articles, their NZB, and a SABnzbd that
//! downloads from it ([`seeded`] for its plugin's corpus to be recorded from).

use std::{
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
};

use palantarr_sdk::testing::eventually_within;

use crate::{ContainerSpec, DockerContainer, images};

/// The group everything is posted to (one INN makes).
pub const GROUP: &str = "local.test";
const POSTER: &str = "e2e <e2e@nntp.test>";
/// A yEnc line's encoded length.
const LINE: usize = 128;

/// One posted part of a file.
pub struct Article {
    /// Its Message-ID, without the angle brackets (as an NZB has it).
    pub message_id: String,
    pub subject: String,
    /// The whole article: headers, a blank line, the yEnc body.
    pub bytes: Vec<u8>,
}

/// `data`, as `name`, in articles of `part_size` bytes each.
pub fn articles(name: &str, data: &[u8], part_size: usize) -> Vec<Article> {
    let total = data.len().div_ceil(part_size);
    let crc = crc32fast::hash(data);
    let tag = format!("{crc:08x}");
    data.chunks(part_size)
        .enumerate()
        .map(|(i, part)| {
            let (n, begin) = (i + 1, i * part_size + 1);
            let message_id = format!("part{n}of{total}.{tag}@nntp.test");
            let subject = format!("\"{name}\" yEnc ({n}/{total})");
            let mut bytes = format!(
                "From: {POSTER}\r\nNewsgroups: {GROUP}\r\nSubject: {subject}\r\nMessage-ID: <{message_id}>\r\n\r\n\
                 =ybegin part={n} total={total} line={LINE} size={} name={name}\r\n=ypart begin={begin} end={}\r\n",
                data.len(),
                begin + part.len() - 1,
            )
            .into_bytes();
            for line in yenc(part) {
                bytes.extend(line);
                bytes.extend(b"\r\n");
            }
            let pcrc = crc32fast::hash(part);
            bytes.extend(
                format!("=yend size={} part={n} pcrc32={pcrc:08x} crc32={crc:08x}\r\n", part.len()).into_bytes(),
            );
            Article { message_id, subject, bytes }
        })
        .collect()
}

/// `data` yEnc-encoded, in lines of about [`LINE`] (an escape may end one a
/// byte past it). Escaped: NUL, CR, LF and `=`; tab and space at either end
/// of a line, and `.` at its start (so no line is NNTP's end).
pub fn yenc(data: &[u8]) -> Vec<Vec<u8>> {
    let mut lines = vec![];
    let mut line = Vec::with_capacity(LINE + 1);
    for (i, b) in data.iter().enumerate() {
        let c = b.wrapping_add(42);
        let ends = line.len() + 1 >= LINE || i + 1 == data.len();
        let escape = matches!(c, 0 | b'\r' | b'\n' | b'=')
            || (line.is_empty() && matches!(c, b'\t' | b' ' | b'.'))
            || (ends && matches!(c, b'\t' | b' '));
        if escape {
            line.extend([b'=', c.wrapping_add(64)]);
        } else {
            line.push(c);
        }
        if ends {
            lines.push(std::mem::take(&mut line));
        }
    }
    lines
}

/// The NZB of `articles`, one file.
pub fn nzb(articles: &[Article]) -> String {
    let date = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
    let subject = articles.first().map(|a| xml(&a.subject)).unwrap_or_default();
    let segments: String = articles
        .iter()
        .enumerate()
        .map(|(i, a)| {
            format!(
                "      <segment bytes=\"{}\" number=\"{}\">{}</segment>\n",
                a.bytes.len(),
                i + 1,
                xml(&a.message_id)
            )
        })
        .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE nzb PUBLIC \"-//newzBin//DTD NZB 1.1//EN\" \"http://www.newzbin.com/DTD/nzb/nzb-1.1.dtd\">\n\
         <nzb xmlns=\"http://www.newzbin.com/DTD/2003/nzb\">\n  \
         <file poster=\"{}\" date=\"{date}\" subject=\"{subject}\">\n    \
         <groups><group>{GROUP}</group></groups>\n    <segments>\n{segments}    </segments>\n  </file>\n</nzb>\n",
        xml(POSTER),
    )
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The NNTP server, and the image it was built as (removed with it).
pub struct Nntp {
    container: Option<DockerContainer>,
    image: images::Image,
}

/// Builds `nntp/` and starts it, ready for readers.
pub async fn boot_nntp() -> Nntp {
    let image = images::built(&Path::new(env!("CARGO_MANIFEST_DIR")).join("nntp"));
    let container = DockerContainer::start(ContainerSpec {
        image,
        container_port: 119,
        env: vec![],
        args: vec![],
        extra_docker_args: vec![],
        temp_dir: None,
    });
    let nntp = Nntp { container: Some(container), image };
    let answered = eventually_within(
        Duration::from_secs(60),
        Duration::from_millis(500),
        || async { nntp.connect().await.map(|_| ()) },
        Result::is_ok,
    )
    .await;
    if let Err(e) = answered {
        panic!("INN isn't answering: {e}\nLogs:\n{}", nntp.c().logs());
    }
    nntp
}

type Session = (BufReader<tokio::net::tcp::OwnedReadHalf>, tokio::net::tcp::OwnedWriteHalf);

impl Nntp {
    fn c(&self) -> &DockerContainer {
        self.container.as_ref().unwrap()
    }

    /// Its address to other containers.
    pub fn bridge_ip(&self) -> String {
        self.c().bridge_ip()
    }

    /// A reader's session, past a greeting that allows posting.
    async fn connect(&self) -> Result<Session, String> {
        let stream = TcpStream::connect(("127.0.0.1", self.c().host_port)).await.map_err(|e| e.to_string())?;
        let (read, write) = stream.into_split();
        let mut session = (BufReader::new(read), write);
        let greeting = reply(&mut session.0).await?;
        if greeting.starts_with("200") { Ok(session) } else { Err(greeting) }
    }

    /// Posts each article, as a newsreader does (`POST`).
    pub async fn post(&self, articles: &[Article]) {
        let (mut read, mut write) = self.connect().await.unwrap_or_else(|e| panic!("connecting: {e}"));
        for a in articles {
            write.write_all(b"POST\r\n").await.unwrap();
            let r = reply(&mut read).await.unwrap();
            assert!(r.starts_with("340"), "POST: {r}");
            // Dot-stuffed, then ended.
            for line in a.bytes.split_inclusive(|b| *b == b'\n') {
                if line.first() == Some(&b'.') {
                    write.write_all(b".").await.unwrap();
                }
                write.write_all(line).await.unwrap();
            }
            write.write_all(b".\r\n").await.unwrap();
            let r = reply(&mut read).await.unwrap();
            assert!(r.starts_with("240"), "posting {}: {r}\nLogs:\n{}", a.message_id, self.c().logs());
        }
        write.write_all(b"QUIT\r\n").await.unwrap();
    }
}

impl Drop for Nntp {
    fn drop(&mut self) {
        drop(self.container.take());
        let _ = std::process::Command::new("docker").args(["rmi", self.image.as_str()]).output();
    }
}

async fn reply(read: &mut BufReader<tokio::net::tcp::OwnedReadHalf>) -> Result<String, String> {
    let mut line = String::new();
    read.read_line(&mut line).await.map_err(|e| e.to_string())?;
    Ok(line.trim_end().to_owned())
}

/// A SABnzbd and its API key.
pub struct BootedSabnzbd {
    pub container: DockerContainer,
    pub api_key: String,
}

/// Starts SABnzbd with the NNTP server at `nntp_host` as its one server.
pub async fn boot_sabnzbd(nntp_host: &str) -> BootedSabnzbd {
    let container = DockerContainer::start(ContainerSpec {
        image: images::SABNZBD,
        container_port: 8080,
        env: vec![("PUID", "1000"), ("PGID", "1000"), ("TZ", "UTC")],
        args: vec![],
        extra_docker_args: vec![],
        temp_dir: None,
    });
    container.wait_http("/api?mode=version", Duration::from_secs(90), |s| s == 200).await;
    // The key it made itself.
    let key = |ini: &String| {
        ini.lines()
            .find_map(|l| l.strip_prefix("api_key = "))
            .map(str::trim)
            .filter(|k| !k.is_empty())
            .map(str::to_owned)
    };
    let written = || async { container.exec(&["cat", "/config/sabnzbd.ini"]).unwrap_or_default() };
    let ini =
        eventually_within(Duration::from_secs(60), Duration::from_millis(500), written, |i| key(i).is_some()).await;
    let api_key = key(&ini).unwrap_or_else(|| panic!("no SABnzbd API key:\n{ini}"));
    let server = reqwest::Client::new()
        .get(format!("{}/api", container.base_url))
        .query(&[
            ("output", "json"),
            ("apikey", &api_key),
            ("mode", "set_config"),
            ("section", "servers"),
            ("name", "e2e"),
            ("host", nntp_host),
            ("port", "119"),
            ("connections", "2"),
            ("ssl", "0"),
            ("enable", "1"),
        ])
        .send()
        .await
        .unwrap();
    let status = server.status();
    let body = server.text().await.unwrap_or_default();
    assert!(status.is_success() && body.contains(nntp_host), "adding the NNTP server ({status}): {body}");
    BootedSabnzbd { container, api_key }
}

impl BootedSabnzbd {
    /// Its API's answer to `params`, as JSON.
    async fn api(&self, params: &[(&str, &str)]) -> serde_json::Value {
        let r = reqwest::Client::new()
            .get(format!("{}/api", self.container.base_url))
            .query(&[("output", "json"), ("apikey", self.api_key.as_str())])
            .query(params)
            .send()
            .await
            .unwrap();
        let status = r.status();
        let body = r.text().await.unwrap_or_default();
        assert!(status.is_success(), "{params:?} ({status}): {body}");
        serde_json::from_str(&body).unwrap_or_else(|e| panic!("{params:?}: {e}: {body}"))
    }

    /// Adds `nzb` as the job `name` (paused, if so) in `category`: its id.
    async fn add(&self, name: &str, nzb: &str, category: &str, paused: bool) -> String {
        let path = format!("/config/{name}.nzb");
        self.container.exec(&["sh", "-c", &format!("cat > '{path}' <<'NZB'\n{nzb}NZB\n")]).unwrap();
        let priority = if paused { "-2" } else { "0" };
        let added = self
            .api(&[
                ("mode", "addlocalfile"),
                ("name", &path),
                ("nzbname", name),
                ("cat", category),
                ("priority", priority),
            ])
            .await;
        added["nzo_ids"][0].as_str().unwrap_or_else(|| panic!("adding {name}: {added}")).to_owned()
    }

    /// The `section`'s (`queue`, `history`) slot for the job `id`, once there.
    async fn slot(&self, section: &str, id: &str, done: impl Fn(&serde_json::Value) -> bool) -> serde_json::Value {
        let listed = || async {
            let all = self.api(&[("mode", section)]).await;
            all[section]["slots"].as_array().and_then(|s| s.iter().find(|x| x["nzo_id"] == id).cloned())
        };
        eventually_within(Duration::from_secs(120), Duration::from_secs(1), listed, |s| s.as_ref().is_some_and(&done))
            .await
            .unwrap_or_else(|| panic!("{id} never settled in its {section}\nLogs:\n{}", self.container.logs()))
    }
}

/// A SABnzbd that has downloaded one film's file (in its history) and
/// holds another paused in its queue, as its corpus is recorded from: the
/// paused job's id is the made-up value `job`. The NNTP server is gone
/// once it's seeded.
pub async fn seeded() -> crate::seed::Seeded {
    let nntp = boot_nntp().await;
    let files = [("The.General.1926.txt", "movies", false), ("Nosferatu.1922.txt", "movies", true)];
    let posted: Vec<_> =
        files.iter().map(|(name, ..)| articles(name, format!("{name}\n").repeat(3000).as_bytes(), 16 * 1024)).collect();
    for a in &posted {
        nntp.post(a).await;
    }
    let sab = boot_sabnzbd(&nntp.bridge_ip()).await;
    let mut job = String::new();
    for ((name, category, paused), articles) in files.iter().zip(&posted) {
        let id = sab.add(name.trim_end_matches(".txt"), &nzb(articles), category, *paused).await;
        if *paused {
            sab.slot("queue", &id, |s| s["status"] == "Paused").await;
            job = id;
        } else {
            sab.slot("history", &id, |s| s["status"] == "Completed").await;
        }
    }
    crate::seed::Seeded { containers: vec![sab.container], secret: sab.api_key, named: vec![("job", job)] }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// yEnc's decoding, as a downloader does it.
    fn unyenc(lines: &[Vec<u8>]) -> Vec<u8> {
        let mut out = vec![];
        for line in lines {
            let mut bytes = line.iter();
            while let Some(&c) = bytes.next() {
                let c = if c == b'=' { bytes.next().unwrap().wrapping_sub(64) } else { c };
                out.push(c.wrapping_sub(42));
            }
        }
        out
    }

    #[test]
    fn every_byte_survives_yenc() {
        let data: Vec<u8> = (0..4).flat_map(|_| 0..=255u8).collect();
        let lines = yenc(&data);
        assert_eq!(unyenc(&lines), data);
        for line in &lines {
            assert!(line.len() <= LINE + 1, "{} long", line.len());
            assert!(!line.iter().any(|b| matches!(b, 0 | b'\r' | b'\n')), "{line:?}");
            assert!(!matches!(line[0], b'.' | b' ' | b'\t'), "{line:?}");
            assert!(!matches!(line[line.len() - 1], b' ' | b'\t'), "{line:?}");
        }
    }

    #[test]
    fn the_critical_bytes_are_escaped() {
        // 214 + 42 wraps to NUL; 224 to LF, 227 to CR, 19 to `=`.
        assert_eq!(yenc(&[214, 224, 227, 19, 0]), vec![b"=@=J=M=}*".to_vec()]);
        // `.` (4 + 42) starts a line escaped, and is plain inside one.
        assert_eq!(yenc(&[4, 4]), vec![b"=n.".to_vec()]);
        // A space (246 + 42) ends a line escaped.
        assert_eq!(yenc(&[0, 246]), vec![b"*=`".to_vec()]);
    }

    #[test]
    fn a_file_is_its_articles_parts() {
        let data: Vec<u8> = (0..1000u32).map(|i| (i * 7) as u8).collect();
        let parts = articles("a b.bin", &data, 400);
        assert_eq!(parts.len(), 3);
        let crc = format!("{:08x}", crc32fast::hash(&data));
        let mut joined = vec![];
        for (i, a) in parts.iter().enumerate() {
            let text = String::from_utf8_lossy(&a.bytes);
            let (head, body) = text.split_once("\r\n\r\n").unwrap();
            assert!(head.contains(&format!("Message-ID: <{}>", a.message_id)), "{head}");
            assert!(head.contains(&format!("Subject: \"a b.bin\" yEnc ({}/3)", i + 1)), "{head}");
            assert!(body.starts_with(&format!("=ybegin part={} total=3 line=128 size=1000 name=a b.bin\r\n", i + 1)));
            let (begin, end) = (i * 400 + 1, (i * 400 + 400).min(1000));
            assert!(body.contains(&format!("=ypart begin={begin} end={end}\r\n")), "{body}");
            assert!(body.ends_with(&format!("crc32={crc}\r\n")), "{body}");
            let raw = a.bytes.split(|b| *b == b'\n').skip_while(|l| !l.starts_with(b"=ypart"));
            let lines: Vec<Vec<u8>> = raw
                .skip(1)
                .take_while(|l| !l.starts_with(b"=yend"))
                .map(|l| l.strip_suffix(b"\r").unwrap().to_vec())
                .collect();
            joined.extend(unyenc(&lines));
        }
        assert_eq!(joined, data);
    }

    #[test]
    fn the_nzb_names_each_article_in_order() {
        let parts = articles("x.txt", &[1; 10], 4);
        let nzb = nzb(&parts);
        assert!(nzb.contains(r#"subject="&quot;x.txt&quot; yEnc (1/3)""#), "{nzb}");
        assert!(nzb.contains(r#"poster="e2e &lt;e2e@nntp.test&gt;""#), "{nzb}");
        assert!(nzb.contains("<group>local.test</group>"), "{nzb}");
        for (i, a) in parts.iter().enumerate() {
            let seg = format!(r#"<segment bytes="{}" number="{}">{}</segment>"#, a.bytes.len(), i + 1, a.message_id);
            assert!(nzb.contains(&seg), "{seg} in {nzb}");
        }
    }
}
