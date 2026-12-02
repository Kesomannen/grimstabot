use anyhow::{Context as _, bail};
use serenity::all::{
    Builder, CommandOptionType, CreateCommand, CreateCommandOption, CreateInteractionResponse,
    CreateInteractionResponseMessage, CreateMessage, EditInteractionResponse, ResolvedValue,
};
use tracing::{debug, error};

use crate::commands::{CommandContext, Router};

pub fn commands() -> Router {
    Router::new()
        .register(
            "join",
            CreateCommand::new("join").description("Gå med i en röstkanal."),
            join,
        )
        .register(
            "play",
            CreateCommand::new("play").description("Spela upp en ljudfil."),
            play,
        )
        .register(
            "leave",
            CreateCommand::new("leave").description("Lämna en röstkanal."),
            leave,
        )
        .register(
            "ask",
            CreateCommand::new("ask")
                .description("Ställ en fråga till botten.")
                .add_option(
                    CreateCommandOption::new(
                        CommandOptionType::String,
                        "prompt",
                        "Fråga att ställa till botten.",
                    )
                    .required(true),
                ),
            ask,
        )
}

async fn join(ctx: CommandContext) -> anyhow::Result<()> {
    let (guild_id, channel_id) = if let Some(guild_id) = ctx.interaction.guild_id {
        let guild = guild_id
            .to_guild_cached(&ctx.discord.cache)
            .context("failed to get interaction guild")?;
        let channel_id = guild
            .voice_states
            .get(&ctx.interaction.user.id)
            .and_then(|voice_state| voice_state.channel_id)
            .context("user is not in a voice channel")?;

        (guild.id, channel_id)
    } else {
        bail!("interaction is not in a guild");
    };

    let content = format!("Attempting to join voice channel <#{}>...", channel_id);

    send_response(&ctx, content).await?;

    let mut receiver = ctx.state.voice.start_session(guild_id, channel_id).await?;

    let discord_clone = ctx.discord.clone();
    let voice_clone = ctx.state.voice.clone();
    tokio::spawn(async move {
        while let Some((user_id, transcribed)) = receiver.recv().await {
            if STOP_TRIGGERS
                .iter()
                .any(|trigger| transcribed.to_lowercase().contains(trigger))
            {
                voice_clone.stop(guild_id).await.ok();
            }

            if DAIDALOS_TRIGGERS
                .iter()
                .any(|trigger| transcribed.to_lowercase().contains(trigger))
            {
                voice_clone.play(guild_id, AUDIO).await.ok();
            }

            let text = if let Some(user_id) = user_id {
                format!("<@{}>: {}", user_id, transcribed)
            } else {
                transcribed
            };

            if let Err(err) = CreateMessage::new()
                .content(text)
                .execute(&discord_clone.http, (channel_id, Some(guild_id)))
                .await
            {
                error!("failed to send transcribed audio: {err:#}");
            }
        }
    });

    edit_response(&ctx, "Joined channel!").await?;

    Ok(())
}

const AUDIO: &'static [u8] = include_bytes!("../../audio.mp3");
const DAIDALOS_TRIGGERS: &[&str] = &[
    "dai da loss",
    "taida loss",
    "dajda loss",
    "daedalos",
    "bye, dalos",
    "dära loss",
    "nej, donalds",
    "tidalos",
    "tidal ofs",
    "deidala oss",
    "tidala oss",
    "dæda låts",
    "dai, danos",
    "läida loss",
    "labyrint",
    "taurus",
    "bulten",
    "muttern",
    "krampus",
    "gronken",
    "flip",
    "slajm",
    "slime",
];
const STOP_TRIGGERS: &[&str] = &["träl", "goop", "värmland"];

async fn play(ctx: CommandContext) -> anyhow::Result<()> {
    let guild_id = ctx
        .interaction
        .guild_id
        .context("interaction is not in a guild")?;
    let content = format!("Attempting to play audio in voice channel...");

    send_response(&ctx, content).await?;

    ctx.state.voice.play(guild_id, AUDIO).await?;

    Ok(())
}

async fn leave(ctx: CommandContext) -> anyhow::Result<()> {
    let guild_id = ctx
        .interaction
        .guild_id
        .context("interaction is not in a guild")?;

    let content = format!("Attempting to leave voice channel...");

    send_response(&ctx, content).await?;

    ctx.state.voice.end_session(guild_id).await?;

    edit_response(&ctx, "Left channel!").await?;

    Ok(())
}

async fn ask(ctx: CommandContext) -> anyhow::Result<()> {
    let options = ctx.interaction.data.options();

    let question = options
        .get(0)
        .and_then(|opt| {
            let ResolvedValue::String(value) = &opt.value else {
                return None;
            };

            return Some(value);
        })
        .context("user prompt is missing")?;

    ctx.interaction.defer(&ctx.discord.http).await?;

    let user = &ctx.interaction.user;
    let name = user.global_name.as_deref().unwrap_or(&user.name);

    let response = ctx.state.chat.ask(user.id, name, *question).await?;

    debug!(%response, "received response from deepseek");

    edit_response(&ctx, response).await?;

    Ok(())
}

async fn send_response(ctx: &CommandContext, message: impl Into<String>) -> anyhow::Result<()> {
    ctx.interaction
        .create_response(
            &ctx.discord.http,
            CreateInteractionResponse::Message(
                CreateInteractionResponseMessage::new().content(message.into()),
            ),
        )
        .await?;

    Ok(())
}

async fn edit_response(ctx: &CommandContext, message: impl Into<String>) -> anyhow::Result<()> {
    ctx.interaction
        .edit_response(
            &ctx.discord.http,
            EditInteractionResponse::new().content(message.into()),
        )
        .await?;

    Ok(())
}
