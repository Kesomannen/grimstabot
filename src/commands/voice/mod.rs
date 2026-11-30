use serenity::all::{
    CommandInteraction, Context, CreateInteractionResponse, CreateInteractionResponseMessage,
    EditInteractionResponse,
};

pub mod join;
pub mod leave;
pub mod play;
mod receiver;

async fn send_response(
    interaction: &CommandInteraction,
    ctx: &Context,
    message: impl Into<String>,
) -> anyhow::Result<()> {
    interaction
        .create_response(
            &ctx.http,
            CreateInteractionResponse::Message(
                CreateInteractionResponseMessage::new().content(message.into()),
            ),
        )
        .await?;

    Ok(())
}

async fn edit_response(
    interaction: &CommandInteraction,
    ctx: &Context,
    message: impl Into<String>,
) -> anyhow::Result<()> {
    interaction
        .edit_response(
            &ctx.http,
            EditInteractionResponse::new().content(message.into()),
        )
        .await?;

    Ok(())
}
