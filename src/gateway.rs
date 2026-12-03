//! The gateway: one connection, kept by heartbeats, its session resumed if
//! there is one (else a new one identified), its events given to the bot.

use crate::message::Message;
use crate::types::{DiscordEvent, EventType, Interaction, Opcode};
use crate::{Error, Log, state};
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::time::{Duration, interval};
use tokio_tungstenite::{connect_async, tungstenite::protocol::Message as Ws};

/// GUILDS, GUILD_MESSAGES, MESSAGE_CONTENT.
const INTENTS: u64 = (1 << 0) | (1 << 9) | (1 << 15);

/// One connection, till it's dropped (an error) or the session is refused
/// (Ok: connect again with a new one).
pub(crate) async fn connect() -> Result<(), Error> {
    let url = crate::rest::gateway_url().await?;
    let (ws, _) = connect_async(&url).await?;
    let (mut write, mut read) = ws.split();
    let sequence = || state().session.lock().unwrap().sequence;

    // Hello first: the heartbeat's interval.
    let interval_ms = loop {
        let Some(msg) = read.next().await else { return Ok(()) };
        if let Ws::Text(text) = msg? {
            let event: DiscordEvent = serde_json::from_str(&text)?;
            if event.opcode() == Opcode::Hello {
                break event.d.and_then(|d| d["heartbeat_interval"].as_u64()).ok_or_else(|| Error::new("hello_without_interval"))?;
            }
        }
    };

    let session_id = state().session.lock().unwrap().session_id.clone();
    let hello = match session_id {
        Some(sid) => {
            crate::log(Log::Resume { session_id: sid.clone(), sequence: sequence() });
            json!({"op": Opcode::Resume as u8, "d": {"token": crate::token(), "session_id": sid, "seq": sequence()}})
        }
        None => {
            crate::log(Log::Identify);
            json!({"op": Opcode::Identify as u8, "d": {"token": crate::token(), "intents": INTENTS,
                "properties": {"os": "linux", "browser": "discord-rs", "device": "discord-rs"}}})
        }
    };
    write.send(Ws::Text(hello.to_string().into())).await?;

    let mut heartbeat = interval(Duration::from_millis(interval_ms));
    heartbeat.tick().await;
    loop {
        tokio::select! {
            _ = heartbeat.tick() => {
                let beat = json!({"op": Opcode::Heartbeat as u8, "d": sequence()});
                write.send(Ws::Text(beat.to_string().into())).await?;
                crate::log(Log::Heartbeat);
            }
            msg = read.next() => {
                let Some(msg) = msg else { return Err(Error::new("gateway_closed")) };
                let Ws::Text(text) = msg? else { continue };
                let event: DiscordEvent = serde_json::from_str(&text)?;
                if let Some(s) = event.s {
                    crate::save_session(|x| x.sequence = Some(s));
                }
                match event.opcode() {
                    Opcode::Dispatch => dispatch(event),
                    Opcode::InvalidSession => {
                        crate::log(Log::InvalidSession);
                        crate::save_session(|x| *x = Default::default());
                        return Ok(());
                    }
                    _ => {}
                }
            }
        }
    }
}

/// An event given to the bot (each in its own task: a slow answer holds
/// nothing up).
fn dispatch(event: DiscordEvent) {
    let kind = event.event_type();
    let Some(d) = event.d else { return };
    match kind {
        EventType::Ready => {
            if let Some(sid) = d["session_id"].as_str() {
                crate::save_session(|x| x.session_id = Some(sid.to_string()));
                crate::log(Log::Ready { session_id: sid.to_string() });
            }
            if let Some(id) = d["user"]["id"].as_str() {
                *state().user_id.lock().unwrap() = Some(id.to_string());
            }
        }
        EventType::Resumed => crate::log(Log::Resumed),
        EventType::InteractionCreate => match serde_json::from_value::<Interaction>(d) {
            Ok(i) => {
                let bot = state().bot.clone();
                tokio::spawn(async move { bot.interaction(i).await });
            }
            Err(e) => eprintln!("[ERROR] INTERACTION_CREATE not read: {e}"),
        },
        EventType::MessageCreate => match serde_json::from_value::<Message>(d) {
            Ok(m) => {
                let bot = state().bot.clone();
                tokio::spawn(async move { bot.message(m).await });
            }
            Err(e) => eprintln!("[ERROR] MESSAGE_CREATE not read: {e}"),
        },
        EventType::Unknown => {}
    }
}
