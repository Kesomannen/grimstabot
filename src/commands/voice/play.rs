use anyhow::Context as _;
use serenity::all::{CommandInteraction, Context, CreateCommand};
use songbird::tracks::Track;

use crate::AppState;

pub fn register() -> CreateCommand {
    CreateCommand::new("play").description("Spela upp en ljudfil.")
}

#[tracing::instrument(skip_all)]
pub async fn run(
    interaction: &CommandInteraction,
    ctx: &Context,
    state: &AppState,
) -> anyhow::Result<()> {
    let guild_id = interaction
        .guild_id
        .context("interaction is not in a guild")?;
    let content = format!("Attempting to play audio in voice channel...");
    super::send_response(interaction, ctx, content).await?;

    let handler = state
        .voice
        .get(guild_id)
        .context("not in a voice channel")?;

    let bytes = include_bytes!("../../../freddy-beatbox.mp3");

    {
        let mut lock = handler.lock().await;
        lock.play(Track::new(bytes.into()));
    }

    Ok(())
}
