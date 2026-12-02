use std::sync::Arc;

use anyhow::Result;
use serenity::{
    all::{
        Builder, Color, Context, CreateEmbed, EditInteractionResponse, EventHandler, GuildId, Http,
        Interaction, Message, Ready, UserId,
    },
    async_trait,
};
use tokio_cron_scheduler::{Job, JobScheduler};
use tracing::{error, info};

use crate::commands::CommandContext;

mod commands;
pub mod hakan;
pub mod storage;
pub mod voice;

#[derive(Debug, Clone)]
pub struct AppState {
    db: sqlx::PgPool,
    storage: storage::Client,
    http: reqwest::Client,
    voice: voice::Voice,
    chat: voice::chat::Chat,
}

impl AppState {
    pub fn new(
        db: sqlx::PgPool,
        storage: storage::Client,
        http: reqwest::Client,
        voice: voice::Voice,
        chat: voice::chat::Chat,
    ) -> Self {
        Self {
            db,
            storage,
            http,
            voice,
            chat,
        }
    }
}

pub struct Bot {
    state: AppState,
}

impl Bot {
    pub fn new(state: AppState) -> Self {
        Self { state }
    }
}

const GUILD: GuildId = GuildId::new(916599635001368616);
const USER: UserId = UserId::new(1278772680505688217);

#[async_trait]
impl EventHandler for Bot {
    async fn ready(&self, ctx: Context, ready: Ready) {
        let commands = commands::commands().list().map(|c| c.create()).collect();
        GUILD.set_commands(&ctx.http, commands).await.unwrap();

        if let Err(err) = setup_hakan_chron_job(ctx.http.clone(), self.state.clone()).await {
            error!("failed to start hakan chron job: {err:#}");
        }

        info!(username = ready.user.name, "ready");
    }

    async fn interaction_create(&self, ctx: Context, interaction: Interaction) {
        let Interaction::Command(command) = interaction else {
            return;
        };

        info!(name = command.data.name, "received command interaction");

        let name = command.data.name.clone();
        let token = command.token.clone();
        let command_ctx = CommandContext::new(command, ctx.clone(), self.state.clone());

        let res = commands::commands().run(&name, command_ctx).await;

        if let Err(err) = res {
            error!("failed to handle command: {err:#}");

            let response = CreateEmbed::new()
                .color(Color::RED)
                .title("An error occured!")
                .description(format!("`{err:#}`"));

            EditInteractionResponse::new()
                .add_embed(response)
                .execute(&ctx.http, &token)
                .await
                .ok();
        }
    }

    async fn message(&self, ctx: Context, msg: Message) {
        if msg.author.bot {
            return;
        }

        if !msg.content.to_lowercase().contains("jarvis") && !msg.mentions_user_id(USER) {
            return;
        }

        let name = msg
            .author
            .global_name
            .as_deref()
            .unwrap_or(&msg.author.name);

        let typing = msg.channel_id.start_typing(&ctx.http);

        let res = self.state.chat.ask(msg.author.id, name, &msg.content).await;

        typing.stop();

        match res {
            Ok(response) => {
                if let Err(err) = msg.reply(&ctx.http, response).await {
                    error!("failed to reply to message: {err:#}");
                }
            }
            Err(err) => {
                error!("failed to get response from chat: {err:#}");
            }
        }
    }
}

async fn setup_hakan_chron_job(http: Arc<Http>, state: AppState) -> Result<()> {
    let scheduler = JobScheduler::new().await?;

    let job = Job::new_async("0 0 7 * * *", move |_uuid, _l| {
        let http = http.clone();
        let state = state.clone();

        Box::pin(async move {
            info!("running daily hakan update");

            if let Err(err) = hakan::update::send(&http, &state).await {
                error!("failed to send hakan update: {err:#}");
            }
        })
    })
    .unwrap();

    scheduler.add(job).await?;
    scheduler.start().await?;

    Ok(())
}
