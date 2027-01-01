use super::*;

/// What a program that wrote `kind` with `data` said, of `size` bytes.
async fn sized(kind: u8, size: u32, data: &[u8]) -> Option<Said<String>> {
    let header = [&[kind, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0][..], &size.to_be_bytes()].concat();
    let all = [&header[..], data].concat();
    next(&mut &all[..], |line| line.strip_prefix("own ").map(str::to_owned)).await
}

async fn said(line: &str) -> Option<Said<String>> {
    sized(3, u32::try_from(line.len()).expect("a short line"), line.as_bytes()).await
}

#[tokio::test]
async fn each_word_is_what_every_program_says_or_its_own() {
    let size = SessionSize { width: 1920, height: 1080 };
    let sound = ToPlayer::Sound { codec: "opus".into(), rate: 48000, channels: 2 };
    for (line, means) in [
        ("ended", Said::Ended(End::over(""))),
        ("ended The disc is over", Said::Ended(End::over("The disc is over"))),
        ("failed It can't be read", Said::Ended(End::failed("It can't be read"))),
        ("picture avc1.4D402A 1920 1080", Said::Codec(ToPlayer::Picture { codec: "avc1.4D402A".into(), size })),
        ("sound opus 48000 2", Said::Codec(sound)),
        ("own word", Said::Own("word".into())),
    ] {
        assert_eq!(said(line).await, Some(means), "{line}");
    }
}

#[tokio::test]
async fn words_that_say_nothing_whole_are_left_out() {
    for line in [
        "",
        "news",
        "picture",
        "picture jpeg",
        "picture jpeg 720",
        "picture jpeg wide 576",
        "picture jpeg 720 -1",
        "sound opus 48000",
        "sound opus fast 2",
        "sound opus 48000 70000000000",
        "sound opus 48000 100000",
    ] {
        assert_eq!(said(line).await, None, "{line}");
    }
}

#[tokio::test]
async fn a_program_that_breaks_off_or_says_too_much_at_once_is_over() {
    assert_eq!(sized(1, 4, b"abcd").await, Some(Said::Frame(SessionFrame::picture(0, false, b"abcd".to_vec()))));
    assert_eq!(sized(1, 4, b"abc").await, None, "broken off");
    assert_eq!(sized(1, DATA_MAX + 1, b"abcd").await, None, "too much");
    assert_eq!(next(&mut &b"short"[..], |_| None::<String>).await, None);
}
