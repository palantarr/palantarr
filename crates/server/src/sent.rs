//! What a UI-facing write says ([`Sent`]).

use axum::{
    Json,
    extract::{FromRequest, OptionalFromRequest, Request, rejection::JsonRejection},
    http::StatusCode,
    response::Response,
};
use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::Value;

use crate::api::error;

/// A write's JSON body, all of it understood: one with a field that isn't
/// `T`'s, at any depth, is refused (422) naming it, where [`Json`] would
/// pass over it and the write be answered as done. For the UI's API alone:
/// a plugin's says what a later version of the contract may (additive).
pub struct Sent<T>(pub T);

impl<T: DeserializeOwned> Sent<T> {
    #[allow(clippy::result_large_err)] // the refusal is the answer
    fn read(body: Value) -> Result<Self, Response> {
        let mut unknown = None;
        let read = serde_ignored::deserialize(body, |path| {
            unknown.get_or_insert_with(|| path.to_string());
        });
        let refused = |why: String| error(StatusCode::UNPROCESSABLE_ENTITY, why);
        // Named first: a field misspelled is often one missing, too.
        match (unknown, read) {
            (Some(field), _) => Err(refused(format!("unknown field `{}`", field.replace(".?", "")))),
            (None, Err(e)) => Err(refused(e.to_string())),
            (None, Ok(body)) => Ok(Sent(body)),
        }
    }
}

fn unread(e: &JsonRejection) -> Response {
    error(e.status(), e.body_text())
}

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Sent<T> {
    type Rejection = Response;

    async fn from_request(req: Request, state: &S) -> Result<Self, Response> {
        let Json(body) = <Json<Value> as FromRequest<S>>::from_request(req, state).await.map_err(|e| unread(&e))?;
        Self::read(body)
    }
}

/// None where there's no body.
impl<T: DeserializeOwned, S: Send + Sync> OptionalFromRequest<S> for Sent<T> {
    type Rejection = Response;

    async fn from_request(req: Request, state: &S) -> Result<Option<Self>, Response> {
        let body = <Json<Value> as OptionalFromRequest<S>>::from_request(req, state).await.map_err(|e| unread(&e))?;
        match body {
            Some(Json(body)) => Self::read(body).map(Some),
            None => Ok(None),
        }
    }
}

/// `#[serde(deserialize_with = "or_null")]`: a field null clears, which must
/// be said: left out, the body is refused.
pub fn or_null<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    Option::deserialize(d)
}
