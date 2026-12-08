//! The service as one router (docs/boundary-api.md, 「Routes served」): bmo-chat's provider routes and this
//! repository's own `/status`, `/history` and `/messages`, all under the service's token. The binary and the
//! service's tests stand on this one assembly.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Query, Request, State};
use axum::http::header::AUTHORIZATION;
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use bmo_chat::{ChatHealth, ChatProvider, ErrorCode, WireError, provider_router};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::provider::{ReadAnswer, TelegramProvider};
use crate::seam::Standing;

/// Why a route that takes the token was asked without it.
const WRONG_TOKEN: &str = "the token is missing or wrong";

/// How many messages a chat read answers where it asks for no number, and the most it answers at all.
const DEFAULT_MAX: usize = 50;
const LARGEST_MAX: usize = 200;

/// What the service's own routes stand on: the provider, where the residents' parts stand, and the token.
pub struct Served {
  provider: Arc<TelegramProvider>,
  standing: Arc<Standing>,
  token: String,
}

/// The service's routes over `provider`, where the residents' parts stand in `standing`, under `token`.
pub fn service(provider: Arc<TelegramProvider>, standing: Arc<Standing>, token: &str) -> Router {
  let own = Arc::new(Served {
    provider: provider.clone(),
    standing,
    token: token.to_owned(),
  });
  let protocol: Arc<dyn ChatProvider> = provider;

  provider_router(protocol, token).merge(own_routes(own))
}

/// The repository's own routes, under the service's token like every other route of it.
fn own_routes(served: Arc<Served>) -> Router {
  Router::new()
    .route("/status", get(status))
    .route("/messages", get(messages))
    .route("/history", post(history))
    .layer(from_fn_with_state(served.clone(), authorized))
    .with_state(served)
}

fn failure(code: ErrorCode, error: impl Into<String>) -> Response {
  WireError::new(code, error).into_response()
}

async fn authorized(State(served): State<Arc<Served>>, request: Request, next: Next) -> Response {
  let expected = format!("Bearer {}", served.token);
  let given = request.headers().get(AUTHORIZATION).and_then(|value| value.to_str().ok());

  if given == Some(expected.as_str()) {
    next.run(request).await
  } else {
    failure(ErrorCode::Unauthorized, WRONG_TOKEN.to_owned())
  }
}

// An answer of one part of the service: where it stands, and why it stands down where it does.
fn standing(active: bool, reason: Option<String>) -> Value {
  json!({
    "standing": if active { "active" } else { "inactive" },
    "reason": reason,
  })
}

/// What one chat read is asked for: the account it is read for, the chat by its number or by a name, how many messages at most, and the
/// earliest moment it asks for.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MessagesQuery {
  account_id: Option<i64>,
  chat: String,
  max: Option<usize>,
  since: Option<i64>,
}

/// One chat's recent messages for the account the call names, where the relation store says it may read the room,
/// read through an account that read the room, without a room standing for it and nothing sent into the chat; or,
/// where the chat is named by its title, the rooms that name could mean among those, so the caller picks.
async fn messages(State(served): State<Arc<Served>>, Query(asked): Query<MessagesQuery>) -> Response {
  let chat = asked.chat.trim();

  if chat.is_empty() {
    return failure(ErrorCode::BadRequest, "chat is required".to_owned());
  }

  let Some(account) = asked.account_id else {
    return failure(ErrorCode::BadRequest, "accountId is required".to_owned());
  };
  let max = asked.max.unwrap_or(DEFAULT_MAX).clamp(1, LARGEST_MAX);

  match served.provider.read_messages(account, chat, max, asked.since).await {
    ReadAnswer::Messages(messages) => Json(json!({ "messages": messages })).into_response(),
    ReadAnswer::Candidates(candidates) => Json(json!({ "candidates": candidates })).into_response(),
    ReadAnswer::Refused { status, reason } => {
      let code = match status {
        404 => ErrorCode::NotFound,
        503 => ErrorCode::NotReady,
        _ => ErrorCode::Failed,
      };

      failure(code, reason)
    }
  }
}

/// What stands of each part: the bot account, the people's accounts, the history walk and the word of changed
/// profile pictures.
async fn status(State(served): State<Arc<Served>>) -> Response {
  let (every, why) = served.provider.accounts().every_standing();
  let ChatHealth { ready, reason, .. } = served.provider.health();
  let history = served.standing.history();
  let avatars = served.standing.avatars();

  Json(json!({
    "bot": standing(ready, reason),
    "accounts": standing(every, why),
    "history": standing(history.is_none(), history),
    "avatars": standing(avatars.is_none(), avatars),
  }))
  .into_response()
}

/// What a walk of a room's history by hand is asked for: the account, the room, and how far, or how many days of
/// its recent past to fill.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HistoryAsked {
  account_id: i64,
  room_id: i64,
  max: Option<u64>,
  days: Option<f64>,
}

/// One room's history walked by hand through an account's resident, or its recent past filled
/// (docs/boundary-api.md, 「This repository's own routes」).
async fn history(State(served): State<Arc<Served>>, body: axum::body::Bytes) -> Response {
  let asked: HistoryAsked = match serde_json::from_slice(&body) {
    Ok(asked) => asked,
    Err(why) => return failure(ErrorCode::BadRequest, why.to_string()),
  };

  if asked.days.is_some_and(|days| days <= 0.0 || !days.is_finite()) {
    return failure(ErrorCode::BadRequest, "days must be a number above zero".to_owned());
  }

  match served.provider.history(asked.account_id, asked.room_id, asked.max, asked.days).await {
    Ok(()) => Json(json!({ "started": true })).into_response(),
    Err((status, reason)) => {
      let code = match status {
        404 => ErrorCode::NotFound,
        409 => ErrorCode::Conflict,
        503 => ErrorCode::NotReady,
        _ => ErrorCode::Failed,
      };

      failure(code, reason)
    }
  }
}
