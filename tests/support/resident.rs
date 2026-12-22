//! A resident a test reaches straight over HTTP, as the client's transport and as what fetches for the gathering.

use async_trait::async_trait;
use bmo_telegram::node_service::RunFailure;
use bmo_telegram::reader::{Fetcher, ReaderClient, ReaderFetch, Transport};
use bmo_telegram::wire::{Answered, Wire};
use serde_json::Value;

pub struct OverHttp(pub Wire);

#[async_trait]
impl Transport for OverHttp {
  async fn call(&self, method: &str, route: &str, body: Option<&Value>) -> Result<Answered, RunFailure> {
    let answered = match (method, body) {
      ("GET", _) => self.0.get(route).await,
      (_, Some(body)) => self.0.post(route, body).await,
      (_, None) => self.0.post(route, &Value::Null).await,
    };

    answered.map_err(RunFailure::unsent)
  }
}

pub struct Fetches(pub ReaderClient);

#[async_trait]
impl Fetcher for Fetches {
  async fn picture(&self, chat_id: i64, message_id: i64, sent_at: Option<i64>) -> ReaderFetch {
    self.0.picture(chat_id, message_id, sent_at).await
  }

  async fn file(&self, chat_id: i64, message_id: i64, sent_at: i64) -> ReaderFetch {
    self.0.file(chat_id, message_id, sent_at).await
  }
}
