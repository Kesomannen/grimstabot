use anyhow::Context as _;
use serenity::all::{CommandInteraction, Context, CreateCommand};

use crate::AppState;

pub fn register() -> CreateCommand {
    CreateCommand::new("leave").description("Lämna en röstkanal.")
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

    let content = format!("Attempting to leave voice channel...");

    super::send_response(interaction, ctx, content).await?;

    let handler = state
        .voice
        .get(guild_id)
        .context("not in a voice channel")?;

    {
        let mut lock = handler.lock().await;
        lock.leave()
            .await
            .context("failed to leave voice channel")?;
    }

    super::edit_response(interaction, ctx, "Left channel!").await?;

    Ok(())
}
