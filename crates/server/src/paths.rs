//! A path is what it says. A proxy in front resolves dot segments (`.`,
//! `..`) to choose where a request goes, and its login, while the router
//! here takes the path as written: `/api/v1/asset-grants/../../x` is a
//! login-free route to the proxy and `x` here. So a path with one, raw or
//! percent-encoded, is refused, never routed.

use axum::{extract::Request, http::StatusCode, middleware::Next, response::Response};

use crate::api::error;

/// Refuses a request whose path has a dot segment.
pub async fn guard(req: Request, next: Next) -> Response {
    if has_dot_segment(req.uri().path()) {
        return error(StatusCode::BAD_REQUEST, "a path with a '.' or '..' segment");
    }
    next.run(req).await
}

/// Whether `path` has a `.` or `..` segment, a dot written as itself or
/// as `%2e`.
fn has_dot_segment(path: &str) -> bool {
    path.split('/').any(|segment| {
        let dots = segment.to_ascii_lowercase().replace("%2e", ".");
        dots == "." || dots == ".."
    })
}

#[cfg(test)]
mod tests {
    use super::has_dot_segment;

    #[test]
    fn a_dot_segment_is_found_however_it_is_written() {
        for path in ["/a/../b", "/a/./b", "/a/..", "/a/%2e%2E/b", "/a/.%2e", "/%2e"] {
            assert!(has_dot_segment(path), "{path}");
        }
        for path in ["/a/b", "/a/..b", "/a/b.", "/a/%2e%2e%2e", "/"] {
            assert!(!has_dot_segment(path), "{path}");
        }
    }
}
