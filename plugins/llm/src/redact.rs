//! Taking secrets out of text before it goes to a model: a Doctor message
//! can carry a URL with a key in it, or a token. Without a regex crate, so
//! it builds the same for `.wasm`.

/// `text` with secrets replaced by `[redacted]`: a URL's credentials and
/// query string, `key=value` pairs whose key looks secret, and long runs of
/// token-like characters.
pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut after_secret_key = false;
    for word in text.split_inclusive(char::is_whitespace) {
        let bare = word.trim_end();
        if after_secret_key && !bare.is_empty() {
            // `token: abc`: the word after a secret-looking key.
            out.push_str("[redacted]");
            out.push_str(&word[bare.len()..]);
        } else {
            out.push_str(&redact_word(word));
        }
        let lower = bare.to_ascii_lowercase();
        after_secret_key = lower.strip_suffix([':', '=']).is_some_and(|k| SECRET_KEYS.iter().any(|s| k.ends_with(s)));
    }
    out
}

const SECRET_KEYS: [&str; 7] = ["key", "token", "secret", "password", "passwd", "auth", "signature"];

fn redact_word(word: &str) -> String {
    let (body, tail) = match word.find(char::is_whitespace) {
        Some(i) => word.split_at(i),
        None => (word, ""),
    };
    let mut out = body.to_owned();
    // A URL: drop its credentials and query string.
    if let Some(scheme_end) = out.find("://") {
        let rest_start = scheme_end + 3;
        let host_end = out[rest_start..].find(['/', '?', '#']).map_or(out.len(), |i| rest_start + i);
        if let Some(at) = out[rest_start..host_end].rfind('@') {
            out.replace_range(rest_start..rest_start + at, "[redacted]");
        }
        if let Some(q) = out.find('?') {
            out.truncate(q);
            out.push_str("?[redacted]");
        }
    }
    // key=value where the key looks secret.
    if let Some(eq) = out.find(['=', ':'])
        && eq > 0
        && !out.contains("://")
    {
        let key = out[..eq].to_ascii_lowercase();
        if SECRET_KEYS.iter().any(|k| key.ends_with(k)) && eq + 1 < out.len() {
            out.truncate(eq + 1);
            out.push_str("[redacted]");
        }
    }
    // A long token: letters, digits and -_, 24 or more, with a digit in it.
    let token_like = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    let trimmed = out.trim_matches(|c: char| !token_like(c));
    if trimmed.len() >= 24 && trimmed.chars().all(token_like) && trimmed.chars().any(|c| c.is_ascii_digit()) {
        out = out.replace(trimmed, "[redacted]");
    }
    out + tail
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_taken_out_and_the_rest_kept() {
        assert_eq!(
            redact("Films at http://admin:hunter2@films:7878/api?apikey=abc123 refused"),
            "Films at http://[redacted]@films:7878/api?[redacted] refused"
        );
        assert_eq!(redact("set apiKey=abc and token: x9 then"), "set apiKey=[redacted] and token: [redacted] then");
        assert_eq!(redact("key 8f14e45fceea167a5a36dedd4bea2543 was rejected"), "key [redacted] was rejected");
        // Ordinary words, versions and env var names stay.
        let plain = "PALANTARR_FILMS_INTEGRATION_API_KEY isn't set (version 1.2.3, 15 seconds)";
        assert_eq!(redact(plain), plain);
    }
}
