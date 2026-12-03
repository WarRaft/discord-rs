# discord-rs

Talking to Discord from Rust, and nothing else: no bot's features, no
database. Built on tokio, reqwest and tokio-tungstenite, without a
Discord library.

- **The gateway**: one WebSocket kept by heartbeats; a session resumed
  after a reconnect (else a new one), reconnecting after 30 s to 5 min as
  failures repeat.
- **The API (v10)**: slash commands registered, interactions answered,
  messages sent and edited (with files), attachments downloaded; every
  request authorized as the bot and held to a rate (a token bucket).
- **Errors** as a tree of causes, each where it was made.

What a bot does is the program's: it gives a `Bot` to `run`.

```rust
use discord::{Bot, Interaction, Message, MessageSend, Session};

struct Echo;

#[async_trait::async_trait]
impl Bot for Echo {
    async fn interaction(&self, i: Interaction) {
        let _ = discord::rest::respond(&i, "Hi".into()).await;
    }
    async fn message(&self, m: Message) {
        let _ = MessageSend::reply(&m, m.content.clone()).send(&m.channel_id, None).await;
    }
    // Keep it (a database, a file): given back to `run`, it's resumed.
    async fn session(&self, _s: Session) {}
}

// One rustls crypto provider for the process, installed by the program
// (reqwest, the WebSocket and others share it):
// rustls::crypto::aws_lc_rs::default_provider().install_default();
discord::run(token, 40.0, Session::default(), std::sync::Arc::new(Echo)).await
```

Used by the WarRaft site ([website-rs](https://github.com/WarRaft/website-rs)),
which runs the @Raft bot.
