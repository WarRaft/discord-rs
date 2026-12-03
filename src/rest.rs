//! The API (v10): every request authorized as the bot, held to the rate,
//! its rate limit headers given to the bot's log, a failure an [`Error`]
//! with Discord's message.

use crate::types::{ApplicationInfo, DiscordErrorResponse, GatewayBotInfo, Interaction, InteractionResponse, InteractionResponseData};
use crate::{Error, Log};
use reqwest::{Method, RequestBuilder, Response};
use serde::Serialize;
use tokio::sync::OnceCell;

pub const API: &str = "https://discord.com/api/v10";

/// A request to `path` (below [`API`]), authorized.
pub fn request(method: Method, path: &str) -> RequestBuilder {
    crate::http().request(method, format!("{API}{path}")).header("Authorization", format!("Bot {}", crate::token()))
}

/// `request` sent (after the rate allows), its headers logged; the
/// response whatever its status.
pub async fn send(request: RequestBuilder, route: String) -> Result<Response, Error> {
    crate::acquire().await;
    let response = request.send().await?;
    crate::log(Log::Response { route, headers: response.headers().clone() });
    Ok(response)
}

/// As [`send`], a failure (not 2xx) an error.
pub async fn send_ok(request: RequestBuilder, route: String) -> Result<Response, Error> {
    let response = send(request, route.clone()).await?;
    if response.status().is_success() {
        return Ok(response);
    }
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    Err(match serde_json::from_str::<DiscordErrorResponse>(&text) {
        Ok(e) => Error::new("discord_api_error").push_str(format!("{route}: {e}")),
        Err(_) => Error::new("http_error").push_str(format!("{route}: {status} - {text}")),
    })
}

/// A GET of `path`, whatever its status (a 403 says the bot isn't there).
pub async fn get(path: &str) -> Result<Response, Error> {
    send(request(Method::GET, path), format!("GET {path}")).await
}

/// The gateway's address for the bot, and how many sessions it may still
/// start (logged).
pub(crate) async fn gateway_url() -> Result<String, Error> {
    let info: GatewayBotInfo = send_ok(request(Method::GET, "/gateway/bot"), "GET /gateway/bot".into()).await?.json().await?;
    let url = info.url.clone();
    crate::log(Log::SessionLimits(info));
    Ok(format!("{}/?v=10&encoding=json", url.trim_end_matches('/')))
}

/// The bot's application id (asked once).
pub async fn application_id() -> Result<String, Error> {
    static ID: OnceCell<String> = OnceCell::const_new();
    ID.get_or_try_init(|| async {
        let app: ApplicationInfo = send_ok(request(Method::GET, "/oauth2/applications/@me"), "GET /oauth2/applications/@me".into()).await?.json().await?;
        Ok(app.id)
    })
    .await
    .cloned()
}

/// The link that invites the bot to a server (seeing channels, sending
/// messages and files, reading the history); empty if the application id
/// can't be had.
pub async fn invite_url() -> String {
    let Ok(id) = application_id().await else { return String::new() };
    // VIEW_CHANNEL, SEND_MESSAGES, ATTACH_FILES, READ_MESSAGE_HISTORY.
    let permissions = 0x400 | 0x800 | 0x8000 | 0x10000;
    format!("https://discord.com/api/oauth2/authorize?client_id={id}&permissions={permissions}&scope=bot%20applications.commands")
}

/// The bot's slash commands, all of them (replacing what was there).
pub async fn register_commands<C: Serialize>(commands: &[C]) -> Result<(), Error> {
    let id = application_id().await?;
    let path = format!("/applications/{id}/commands");
    send_ok(request(Method::PUT, &path).json(commands), format!("PUT {path}")).await?;
    Ok(())
}

/// An interaction answered with a message.
pub async fn respond(interaction: &Interaction, content: String) -> Result<(), Error> {
    let path = format!("/interactions/{}/{}/callback", interaction.id, interaction.token);
    let body = InteractionResponse { response_type: 4, data: Some(InteractionResponseData { content }) };
    send_ok(request(Method::POST, &path).json(&body), "POST /interactions/callback".into()).await?;
    Ok(())
}
