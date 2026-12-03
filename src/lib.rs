//! Talking to Discord, and nothing else: the gateway (a WebSocket kept
//! open, its session resumed after a reconnect), the API (commands,
//! interactions, messages with files, attachments), requests held to a
//! rate. What a bot does with what it hears is the program's: it gives a
//! [`Bot`] to [`run`], which calls it for every interaction and message,
//! for the session to keep (so a restart resumes it) and for what
//! happened (to log, if it wants).

pub mod attachment;
pub mod error;
mod gateway;
mod limiter;
pub mod message;
pub mod rest;
pub mod types;

pub use error::Error;
pub use message::{Message, MessageReference, MessageSend, User};
pub use types::Interaction;

use async_trait::async_trait;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// The gateway's session: what resuming it needs.
#[derive(Debug, Clone, Default)]
pub struct Session {
    pub session_id: Option<String>,
    pub sequence: Option<u64>,
}

/// What happened, for a bot that logs it.
#[derive(Debug)]
pub enum Log {
    /// A new session asked for.
    Identify,
    /// An old one asked back.
    Resume { session_id: String, sequence: Option<u64> },
    /// The new session given.
    Ready { session_id: String },
    /// The old one back.
    Resumed,
    /// The session refused: a new one next time.
    InvalidSession,
    Heartbeat,
    /// An API response's rate limit headers (`route`: its method and path).
    Response { route: String, headers: reqwest::header::HeaderMap },
    /// How many sessions may still be started (the gateway's answer).
    SessionLimits(types::GatewayBotInfo),
}

/// The program's side: what it does with what Discord says.
#[async_trait]
pub trait Bot: Send + Sync + 'static {
    async fn interaction(&self, interaction: Interaction);
    async fn message(&self, message: Message);
    /// The session changed: kept, it's resumed after a restart (given
    /// back to [`run`]).
    async fn session(&self, session: Session);
    async fn log(&self, _log: Log) {}
}

struct State {
    token: String,
    http: reqwest::Client,
    limiter: limiter::RateLimiter,
    bot: Arc<dyn Bot>,
    session: Mutex<Session>,
    user_id: Mutex<Option<String>>,
}

static STATE: OnceLock<State> = OnceLock::new();

fn state() -> &'static State {
    STATE.get().expect("discord::run not called")
}

/// The bot's token.
pub fn token() -> &'static str {
    &state().token
}

/// The HTTP client the API is reached by.
pub fn http() -> &'static reqwest::Client {
    &state().http
}

/// The bot's own user id (known once the gateway is ready; empty till then).
pub fn bot_user_id() -> String {
    state().user_id.lock().unwrap().clone().unwrap_or_default()
}

/// Waits till another API request may be made.
pub async fn acquire() {
    state().limiter.acquire().await
}

fn log(l: Log) {
    let bot = state().bot.clone();
    tokio::spawn(async move { bot.log(l).await });
}

fn save_session(f: impl FnOnce(&mut Session)) {
    let s = {
        let mut s = state().session.lock().unwrap();
        f(&mut s);
        s.clone()
    };
    let bot = state().bot.clone();
    tokio::spawn(async move { bot.session(s).await });
}

/// Connects (resuming `session` if it has one) and stays connected: a
/// dropped connection is made again, after 30 s to 5 min as failures
/// repeat. `per_second`: API requests at most (40 is safe). Never returns.
pub async fn run(token: String, per_second: f64, session: Session, bot: Arc<dyn Bot>) -> ! {
    let fresh = State {
        token,
        http: reqwest::Client::new(),
        limiter: limiter::RateLimiter::new(per_second),
        bot,
        session: Mutex::new(session),
        user_id: Mutex::new(None),
    };
    if STATE.set(fresh).is_err() {
        panic!("discord::run called twice");
    }
    let mut attempt = 0u32;
    loop {
        attempt += 1;
        match gateway::connect().await {
            Ok(()) => {
                attempt = 0;
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
            Err(e) => {
                e.print_tree();
                let wait = match attempt {
                    1..=2 => 30,
                    3..=4 => 60,
                    5..=6 => 120,
                    _ => 300,
                };
                eprintln!("[RETRY] Reconnecting in {wait} seconds (attempt #{attempt})");
                tokio::time::sleep(Duration::from_secs(wait)).await;
            }
        }
    }
}
