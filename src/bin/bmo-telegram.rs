//! The service's binary (docs/boundary-api.md): `serve` answers the provider's routes, reads the bot account's
//! rooms and the people's accounts until the unit tells it to stop; `health` ends 0 only where the served service
//! answers ready, which a deployment waits on; and `history` asks the served service to walk a room's history by
//! hand through an account. Each reads the environment the deployment's env file supplies.

use std::process::ExitCode;
use std::sync::Arc;

use clap::{Parser, Subcommand};

use bmo_chat::{ChatProvider, ChatReceiver, ChatReceiverLink, ReceiverLinks};
use bmo_telegram::accounts::Accounts;
use bmo_telegram::admission::KeyedCallers;
use bmo_telegram::agency::Agency;
use bmo_telegram::config::Config;
use bmo_telegram::file_ids::FileIds;
use bmo_telegram::identity;
use bmo_telegram::kept_avatars::KeptAvatars;
use bmo_telegram::lines::Lines;
use bmo_telegram::own_numbers::OwnNumbers;
use bmo_telegram::people::People;
use bmo_telegram::person_rooms::PersonRooms;
use bmo_telegram::provider::TelegramProvider;
use bmo_telegram::relations::AccountService;
use bmo_telegram::routes::service;
use bmo_telegram::seam::{Seam, Standing};
use bmo_telegram::seen::Seen;
use bmo_telegram::send::Sending;
use bmo_telegram::telegram::Telegram;
use bmo_telegram::wire::Wire;

// The release this binary runs from, the folder above its `bin/`, where the person's programs stand under `person/`.
fn release() -> Option<std::path::PathBuf> {
  let binary = std::env::current_exe().ok()?;

  binary.parent()?.parent().map(std::path::Path::to_path_buf)
}

#[derive(Parser)]
#[command(
  name = "bmo-telegram",
  version,
  about = "The Telegram chat provider: the bot account, its sends and the people's accounts read on their nodes."
)]
struct Cli {
  #[command(subcommand)]
  command: Command,
}

#[derive(Subcommand)]
enum Command {
  /// The provider's routes answered and the bot account reading its rooms, until the unit tells it to stop.
  Serve,
  /// Whether the served service answers ready: exit code 0 where it does, 1 where it does not.
  Health,
  /// One room's history walked by hand through an account's resident, or its recent past filled.
  History {
    /// The account whose resident walks it.
    #[arg(long)]
    account: i64,
    /// The room, as the provider numbers it.
    #[arg(long)]
    room: i64,
    /// How many messages at most.
    #[arg(long, conflicts_with = "days")]
    max: Option<u64>,
    /// How many days of the room's recent past to fill, in place of the walk.
    #[arg(long)]
    days: Option<f64>,
  },
}

// The stop the served routes answer to: the signal the unit sends, either of them once.
async fn stopped() {
  let interrupted = tokio::signal::ctrl_c();
  let terminated = async {
    #[cfg(unix)]
    match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
      Ok(mut terminate) => {
        terminate.recv().await;
      }
      Err(_) => std::future::pending::<()>().await,
    }
    // A system with no terminate signal is stopped by the interrupt alone.
    #[cfg(not(unix))]
    std::future::pending::<()>().await;
  };

  tokio::select! {
    _ = interrupted => {}
    () = terminated => {}
  }
}

/// The service stood up from the environment: the provider reading its rooms, the people's accounts read on their
/// nodes and the routes served on the loopback, until a stop takes the reading down and ends the process.
async fn serve() -> Result<(), String> {
  let config = Config::from_environment();
  let missing = config.missing();

  if !missing.is_empty() {
    for name in missing {
      if name.contains(' ') {
        eprintln!("telegram: {name}");
      } else {
        eprintln!("telegram: {name} is not set");
      }
    }

    return Err("the configuration is incomplete".to_owned());
  }

  if let Err(why) = std::fs::create_dir_all(&config.data) {
    return Err(format!("the data folder {} could not be made: {why}", config.data.display()));
  }

  let seen = Arc::new(Seen::kept_in(config.data.join("seen.json")));
  let standing = Arc::new(Standing::default());
  let own = Arc::new(OwnNumbers::default());
  let relations = bmo_telegram::relations::from_environment();
  let accounts = Arc::new(Accounts::new(
    Arc::new(People::from_environment(release())),
    own.clone(),
    Some(config.data.join("accounts.json")),
  ));

  if !relations.configured() {
    eprintln!(
      "telegram: {}; no room is read for a person and no person's supervisor bot is read",
      bmo_telegram::relations::UNNAMED
    );
  }

  accounts.relate_through(relations.clone());
  // The slot of machines read on the list's own age, so what the provider declares follows it.
  tokio::spawn({
    let people = accounts.people().clone();

    async move {
      loop {
        people.vacant().await;
        tokio::time::sleep(bmo_telegram::accounts::LONGEST_PAUSE).await;
      }
    }
  });
  let telegram = Arc::new(
    Telegram::new(
      &config.bot_token,
      &config.api,
      Some(accounts.clone()),
      seen.clone(),
      Arc::new(FileIds::kept_in(config.data.join("file-ids.jsonl"))),
      config.data.join("spool"),
    )
    .with_own(own)
    .with_avatar_kept_in(config.data.join("avatar-prefixes.txt"))
    .with_lines(Arc::new(Lines::kept_in(config.data.join("lines.jsonl")))),
  );
  let seam_presence = telegram.clone();
  let avatar = telegram.avatar().clone();
  let sending = Sending {
    picture_root: config.picture_root,
    sticker_set: config.sticker_set,
  };
  let person_rooms = Arc::new(PersonRooms::kept_in(config.data.join("person-rooms.jsonl")));
  let kept = Arc::new(KeptAvatars::in_folder(config.data.join("avatars")));
  // Each supervisor's own bot, as agency registers it (docs/telegram.md, 「A bot for each supervisor」): where the
  // road to agency is not configured nothing is asked, and where agency does not answer the service goes on with
  // no supervisor speaking through a bot of its own, saying why each one was left out.
  let supervisor_bots = match Agency::from_environment() {
    Some(agency) => {
      let (bots, left_out) = agency.supervisor_bots(&config.bot_token, relations.as_ref()).await;

      for why in left_out {
        eprintln!("telegram: {why}");
      }

      bots
    }
    None => Default::default(),
  };
  let provider = Arc::new(
    TelegramProvider::new(
      telegram,
      sending,
      seen.clone(),
      standing.clone(),
      accounts.clone(),
      kept.clone(),
    )
    .with_supervisor_bots(&config.api, &supervisor_bots, &config.data)
    .with_person_rooms(person_rooms.clone()),
  );
  // The link reads the provider's declaration at each typing mark and presence change, and drops one whose
  // capability the provider does not declare now.
  let data_root = bmo_chain::data_root();
  let linked = |token: &str| {
    ChatReceiverLink::new(config.receiver_url.as_str(), token)
      .with_road(bmo_app_transport::apply)
      .declared_by(&provider)
  };
  // Under the unit's key first, with the receiver's token behind it; the token alone where no key is held.
  let links = match identity::key(data_root.as_deref()) {
    Some(key) => {
      ReceiverLinks::new(linked(&key), Some(linked(&config.receiver_token)), || identity::RECEIVER.say())
    }
    None => ReceiverLinks::new(linked(&config.receiver_token), None, || {}),
  };
  let receiver: Arc<dyn ChatReceiver> = Arc::new(links);
  let seam = Arc::new(Seam {
    receiver: receiver.clone(),
    seen,
    standing: standing.clone(),
    presence: seam_presence,
    avatar,
    accounts: accounts.clone(),
    person_rooms,
    bots: provider.bot_numbers(),
    bot_sends: provider.bot_sends(),
    kept,
  });

  accounts.dispatch_to(seam);

  provider.start(receiver).await.map_err(|why| why.to_string())?;

  let on = config.port.clone()?;
  let listener = tokio::net::TcpListener::bind(("127.0.0.1", on)).await.map_err(|why| why.to_string())?;
  let callers = AccountService::from_environment()
    .map(|account| Arc::new(KeyedCallers::new(account).keyed(bmo_chain::data_root())));

  if let (Some(callers), Some(data_root)) = (callers.clone(), data_root) {
    tokio::spawn(async move {
      match callers.declare(&data_root).await {
        Ok(declared) => println!("telegram: {declared} relations declared to the account service"),
        Err(why) => eprintln!("telegram: the relations are not declared: {why}"),
      }
      if let Err(why) = callers.attach(&data_root, on).await {
        eprintln!("telegram: the attachment is not stated: {why}");
      }
    });
  }

  let app = service(provider.clone(), standing, &config.token, callers);

  println!("telegram: serving on 127.0.0.1:{on}");

  // Both roads answer this router: the configured address, and the machine's socket beside its port.
  let served = bmo_app_transport::serving(listener, app)
    .with_graceful_shutdown(stopped())
    .await
    .map_err(|why| why.to_string());

  provider.stop().await;

  served
}

/// The served service asked whether it is ready, for a deployment to wait on.
async fn health() -> Result<(), String> {
  let config = Config::from_environment();

  if config.token.is_empty() {
    return Err("BMO_TELEGRAM_TOKEN is not set".to_owned());
  }

  let answer = Wire::loopback(config.port?, config.token).get("/health").await;

  match answer {
    Ok(answer) if answer.body.get("ready").and_then(|ready| ready.as_bool()) == Some(true) => Ok(()),
    Ok(answer) => {
      let status = answer.status;
      let reason = answer.body.get("reason").and_then(|why| why.as_str()).unwrap_or("the service is down");

      Err(format!("the service answered {status}: {reason}"))
    }
    Err(why) => Err(why),
  }
}

/// A room's history walked by hand through an account: the served service asked, and what it answered said.
async fn history(account: i64, room: i64, max: Option<u64>, days: Option<f64>) -> Result<(), String> {
  let config = Config::from_environment();

  if config.token.is_empty() {
    return Err("BMO_TELEGRAM_TOKEN is not set".to_owned());
  }

  let body = serde_json::json!({ "accountId": account, "roomId": room, "max": max, "days": days });
  let answer = Wire::loopback(config.port?, config.token).post("/history", &body).await?;

  if answer.ok() {
    println!("account {account}'s resident began on room {room}; its log says how it ends");
    Ok(())
  } else {
    Err(format!("the service answered {}: {}", answer.status, answer.reason()))
  }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
  let cli = Cli::parse();

  let ended = match cli.command {
    Command::Serve => serve().await.map(|()| 0),
    Command::Health => health().await.map(|()| 0),
    Command::History {
      account,
      room,
      max,
      days,
    } => history(account, room, max, days).await.map(|()| 0),
  };

  match ended {
    Ok(code) => ExitCode::from(code),
    Err(why) => {
      eprintln!("bmo-telegram: {why}");

      ExitCode::from(1)
    }
  }
}
