//! How long a read may go unanswered: past it, whatever it waited on, it's
//! answered with an error, which a screen shows, with its way to ask again.

use std::time::Duration;

use axum::{
    extract::{Request, State},
    http::{Method, StatusCode},
    middleware::Next,
    response::Response,
};

use crate::api::{AppState, error};

/// Longer than a merged view takes at most, and under the minute after
/// which the web pod's proxy gives up, saying nothing of why.
pub const READ_LIMIT: Duration = Duration::from_secs(55);

/// Answers a read in time, or says it couldn't be. Until it begins to
/// answer: a stream or a file then takes as long as it takes. A change is
/// never cut short: half made, it would be worse than waited for.
pub async fn middleware(State(s): State<AppState>, req: Request, next: Next) -> Response {
    if !matches!(*req.method(), Method::GET | Method::HEAD) {
        return next.run(req).await;
    }
    tokio::time::timeout(s.read_limit, next.run(req)).await.unwrap_or_else(|_| {
        let waited = s.read_limit.as_secs_f32().ceil();
        error(StatusCode::GATEWAY_TIMEOUT, format!("this took over {waited} s, so it was given up: try again"))
    })
}
