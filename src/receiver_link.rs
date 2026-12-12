//! The receiver as this unit calls it (docs/boundary-api.md, 「Calls made on the receiver」): bmo-chat's link under
//! the unit's key and, where the receiver refuses the key, the same call once more over a second link under the
//! receiver's token, whose answer stands.

use std::future::Future;
use std::pin::Pin;

use async_trait::async_trait;
use bmo_chat::{
  AccountQuery, AccountsQuery, AvatarChange, ChatFailure, ChatReceiver, ChatReceiverLink, Deletion,
  GatheredPatch, HandedMessage, HeldMessage, LinkFailure, OwnNode, Page, PresenceChange, ReactionChange,
  ReadChange, ReceiverAccount, ReceiverRoom, RoomMove, RoomQuery, RoomsQuery, TypingMark,
};

use crate::identity::{RECEIVER, refused};

type Asked<'a, T> = Pin<Box<dyn Future<Output = Result<T, ChatFailure>> + Send + 'a>>;

/// The receiver as one link and, where the unit holds a key, a second behind it under the token.
pub struct ReceiverLinks {
  first: ChatReceiverLink,
  old: Option<ChatReceiverLink>,
}

impl ReceiverLinks {
  /// `first`, the link every call is made over, and `old`, the link a call the receiver refused 401 or 403 is made
  /// over once more; none where `first` is already the token's.
  pub fn new(first: ChatReceiverLink, old: Option<ChatReceiverLink>) -> Self {
    Self { first, old }
  }

  async fn asked<T>(
    &self,
    call: impl for<'a> Fn(&'a ChatReceiverLink) -> Asked<'a, T>,
  ) -> Result<T, ChatFailure> {
    let first = call(&self.first).await;

    match (&self.old, &first) {
      (Some(old), Err(failure)) if refuses_credential(failure) => {
        RECEIVER.say();

        call(old).await
      }
      _ => first,
    }
  }
}

fn refuses_credential(failure: &ChatFailure) -> bool {
  matches!(
    failure.downcast_ref::<LinkFailure>(),
    Some(LinkFailure::Answered { status, .. }) if refused(*status)
  )
}

#[async_trait]
impl ChatReceiver for ReceiverLinks {
  async fn hand_over(
    &self,
    room_id: i64,
    message_id: i64,
    message: HandedMessage,
  ) -> Result<HeldMessage, ChatFailure> {
    self.asked(|link| link.hand_over(room_id, message_id, message.clone())).await
  }

  async fn hand_over_through(
    &self,
    room_id: i64,
    message_id: i64,
    account_id: i64,
    message: HandedMessage,
  ) -> Result<HeldMessage, ChatFailure> {
    self
      .asked(|link| link.hand_over_through(room_id, message_id, account_id, message.clone()))
      .await
  }

  async fn gathered(
    &self,
    room_id: i64,
    message_id: i64,
    patch: GatheredPatch,
  ) -> Result<HandedMessage, ChatFailure> {
    self.asked(|link| link.gathered(room_id, message_id, patch.clone())).await
  }

  async fn avatars_changed(&self, change: AvatarChange) -> Result<(), ChatFailure> {
    self.asked(|link| link.avatars_changed(change.clone())).await
  }

  async fn reactions_changed(&self, change: ReactionChange) -> Result<(), ChatFailure> {
    self.asked(|link| link.reactions_changed(change.clone())).await
  }

  async fn deleted(&self, deletion: Deletion) -> Result<(), ChatFailure> {
    self.asked(|link| link.deleted(deletion.clone())).await
  }

  async fn room_moved(&self, moved: RoomMove) -> Result<(), ChatFailure> {
    self.asked(|link| link.room_moved(moved.clone())).await
  }

  async fn typing_marked(&self, mark: TypingMark) -> Result<(), ChatFailure> {
    self.asked(|link| link.typing_marked(mark.clone())).await
  }

  async fn presence_changed(&self, change: PresenceChange) -> Result<(), ChatFailure> {
    self.asked(|link| link.presence_changed(change.clone())).await
  }

  async fn reads_changed(&self, change: ReadChange) -> Result<(), ChatFailure> {
    self.asked(|link| link.reads_changed(change.clone())).await
  }

  async fn room(&self, room_id: i64, query: RoomQuery) -> Result<Option<ReceiverRoom>, ChatFailure> {
    self.asked(|link| link.room(room_id, query.clone())).await
  }

  async fn rooms(&self, query: RoomsQuery) -> Result<Page<ReceiverRoom>, ChatFailure> {
    self.asked(|link| link.rooms(query.clone())).await
  }

  async fn accounts(&self, query: AccountsQuery) -> Result<Page<ReceiverAccount>, ChatFailure> {
    self.asked(|link| link.accounts(query.clone())).await
  }

  async fn account(
    &self,
    account_id: i64,
    query: AccountQuery,
  ) -> Result<Option<ReceiverAccount>, ChatFailure> {
    self.asked(|link| link.account(account_id, query.clone())).await
  }

  async fn own_node(&self, account_id: i64, query: AccountQuery) -> Result<Option<OwnNode>, ChatFailure> {
    self.asked(|link| link.own_node(account_id, query.clone())).await
  }
}
