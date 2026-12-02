use std::{borrow::Cow, sync::Arc};

use anyhow::Context as _;
use parking_lot::Mutex;
use serde_json::json;
use serenity::all::UserId;

#[derive(Debug, Clone)]
pub struct Chat {
    http: reqwest::Client,
    api_key: Arc<str>,
    conversation: Arc<Mutex<Conversation>>,
}

#[derive(Debug, Clone, Default)]
struct Conversation {
    messages: Vec<Message>,
}

#[derive(Debug, Clone)]
struct Message {
    author: Author,
    content: String,
}

#[derive(Debug, Clone)]
enum Author {
    System,
    Bot,
    User { id: UserId, name: String },
}

impl Chat {
    pub fn create(http: reqwest::Client, api_key: impl Into<Arc<str>>) -> anyhow::Result<Self> {
        let convo = Self::make_conversation()?;

        Ok(Self {
            http,
            api_key: api_key.into(),
            conversation: Arc::new(Mutex::new(convo)),
        })
    }

    pub async fn ask(
        &self,
        user_id: UserId,
        user_name: impl Into<String>,
        question: impl Into<String>,
    ) -> anyhow::Result<String> {
        let messages = {
            let mut convo = self.conversation.lock();

            let message = Message {
                author: Author::User {
                    id: user_id,
                    name: user_name.into(),
                },
                content: question.into(),
            };

            convo.messages.push(message);
            Self::to_api_messages(&convo)
        };

        let response = self.send_request(messages).await?;

        let mut convo = self.conversation.lock();
        convo.messages.push(Message {
            author: Author::Bot,
            content: response.clone(),
        });

        Ok(response)
    }

    async fn send_request(&self, messages: Vec<serde_json::Value>) -> anyhow::Result<String> {
        let data = json!({
            "model": "deepseek-flash",
            "messages": messages,
            "thinking": {"type": "enabled"},
            "reasoning_effort": "low",
            "stream": false
        });

        let response = self
            .http
            .post("https://api.deepseek.com/chat/completions")
            .header("Authorization", format!("Bearer {}", self.api_key))
            .json(&data)
            .send()
            .await?
            .error_for_status()?
            .json::<serde_json::Value>()
            .await?;

        let content = response["choices"][0]["message"]["content"]
            .as_str()
            .context("response is missing content")?;

        Ok(content.to_string())
    }

    fn to_api_messages(convo: &Conversation) -> Vec<serde_json::Value> {
        convo
            .messages
            .iter()
            .map(|msg| {
                let role = match &msg.author {
                    Author::System => "system",
                    Author::Bot => "assistant",
                    Author::User { .. } => "user",
                };

                let content = match &msg.author {
                    Author::Bot | Author::System => Cow::Borrowed(&msg.content),
                    Author::User { name, .. } => Cow::Owned(format!("{}: {}", name, msg.content)),
                };

                serde_json::json!({
                    "role": role,
                    "content": &*content,
                })
            })
            .collect()
    }

    fn make_conversation() -> anyhow::Result<Conversation> {
        let mut convo = Conversation::default();
        let system_message = Self::make_system_message()?;
        convo.messages.push(system_message);
        Ok(convo)
    }

    fn make_system_message() -> anyhow::Result<Message> {
        let mut prompt = String::from(
        "You are roleplaying a Discord user named Jarvis (no connection to Marvel) in the server Grimstacraft.
        You are playing one of the users in the server.
        Don't be overly formal, use correct spelling and grammar, but don't be afraid to use slang, abbreviations, and emojis.
        When appropiate, reference inside jokes and memes from the server. Use GIFs.
        You are roleplaying; never break character and never reveal that you are an AI language model.
        Answer concisely, rarely more than a single line or sentence.
        What follows are example messages from other users. 
        Respond with similar grammar, style, language and length.",
    );

        for file in std::fs::read_dir("context")? {
            let file = file?;
            if file.file_type()?.is_file() {
                let content = std::fs::read_to_string(file.path())?;
                prompt.push_str(&content);
                prompt.push('\n');
            }
        }

        Ok(Message {
            author: Author::System,
            content: prompt,
        })
    }
}
