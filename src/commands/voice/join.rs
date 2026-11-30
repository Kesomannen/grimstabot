use anyhow::{bail, Context as _};
use serenity::all::{CommandInteraction, Context, CreateCommand};

use crate::AppState;

pub fn register() -> CreateCommand {
    CreateCommand::new("join").description("Gå med i en röstkanal.")
}

#[tracing::instrument(skip_all)]
pub async fn run(
    interaction: &CommandInteraction,
    ctx: &Context,
    state: &AppState,
) -> anyhow::Result<()> {
    let (guild_id, channel_id) = if let Some(guild_id) = interaction.guild_id {
        let guild = guild_id
            .to_guild_cached(&ctx.cache)
            .context("failed to get interaction guild")?;
        let channel_id = guild
            .voice_states
            .get(&interaction.user.id)
            .and_then(|voice_state| voice_state.channel_id)
            .context("user is not in a voice channel")?;

        (guild.id, channel_id)
    } else {
        bail!("interaction is not in a guild");
    };

    let content = format!("Attempting to join voice channel <#{}>...", channel_id);

    super::send_response(interaction, ctx, content).await?;

    let call = state.voice.join(guild_id, channel_id).await?;

    super::edit_response(interaction, ctx, "Joined channel!").await?;

    Ok(())
}
