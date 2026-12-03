use crate::attachment::Attachment;
use serde::{Deserialize, Serialize};

/// https://discord.com/developers/docs/resources/message
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub author: User,
    pub channel_id: String,
    pub content: String,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub mentions: Vec<User>,
    pub message_reference: Option<MessageReference>,
}

/// https://discord.com/developers/docs/resources/message#message-reference-structure
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MessageReference {
    #[serde(rename = "type")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guild_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fail_if_not_exists: Option<bool>,
}

/// https://discord.com/developers/docs/resources/user#user-object
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct User {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bot: Option<bool>,
}

/// A message to send: text, the message it answers, files.
/// https://discord.com/developers/docs/resources/message#create-message
#[derive(Debug, Default, Serialize)]
pub struct MessageSend {
    pub content: Option<String>,
    pub message_reference: Option<MessageReference>,
    #[serde(skip)]
    pub attachments: Option<Vec<(String, Vec<u8>)>>,
}

impl MessageSend {
    /// Text answering `to` (in its channel).
    pub fn reply(to: &Message, content: impl Into<String>) -> Self {
        Self {
            content: Some(content.into()),
            message_reference: Some(MessageReference { message_id: Some(to.id.clone()), ..Default::default() }),
            attachments: None,
        }
    }

    /// Sent to `channel_id` (POST), or editing `message_id` there (PATCH).
    pub async fn send(&self, channel_id: &str, message_id: Option<&str>) -> Result<Message, crate::Error> {
        use reqwest::Method;
        let (method, path) = match message_id {
            Some(id) => (Method::PATCH, format!("/channels/{channel_id}/messages/{id}")),
            None => (Method::POST, format!("/channels/{channel_id}/messages")),
        };
        let mut request = crate::rest::request(method.clone(), &path);
        request = match &self.attachments {
            Some(files) => {
                use reqwest::multipart::{Form, Part};
                let mut form = Form::new().text("payload_json", serde_json::to_string(self)?);
                for (i, (name, data)) in files.iter().enumerate() {
                    let part = Part::bytes(data.clone()).file_name(name.clone()).mime_str("application/octet-stream")?;
                    form = form.part(format!("files[{i}]"), part);
                }
                request.multipart(form)
            }
            None => request.json(self),
        };
        let route = format!("{method} /channels/{{channel}}/messages{}", if message_id.is_some() { "/{message}" } else { "" });
        Ok(crate::rest::send_ok(request, route).await?.json().await?)
    }
}
