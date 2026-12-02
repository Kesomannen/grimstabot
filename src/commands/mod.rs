use std::{future::Future, pin::Pin};

use anyhow::bail;
use serenity::all::{CommandInteraction, Context, CreateCommand};

use crate::AppState;

mod hakan;
mod voice;

#[derive(Default)]
pub struct Router {
    commands: Vec<Command>,
}

impl Router {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<F, Fut>(mut self, name: &'static str, create: CreateCommand, run: F) -> Self
    where
        F: for<'a> Fn(CommandContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        self.commands.push(Command::new(name, create, run));
        self
    }

    pub fn merge(mut self, other: Router) -> Self {
        self.commands.extend(other.commands);
        self
    }

    pub fn list(&self) -> impl Iterator<Item = &Command> {
        self.commands.iter()
    }

    pub fn find(&self, name: &str) -> Option<&Command> {
        self.commands.iter().find(|c| c.name() == name)
    }

    pub async fn run(&self, name: &str, ctx: CommandContext) -> anyhow::Result<()> {
        if let Some(command) = self.find(name) {
            command.run(ctx).await
        } else {
            bail!("command not found: {name}");
        }
    }
}

#[derive(Clone, Debug)]
pub struct CommandContext {
    interaction: CommandInteraction,
    discord: Context,
    state: AppState,
}

impl CommandContext {
    pub fn new(interaction: CommandInteraction, discord: Context, state: AppState) -> Self {
        Self {
            interaction,
            discord,
            state,
        }
    }
}

type CommandRunFn = Box<
    dyn Fn(CommandContext) -> Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + 'static>>
        + Send
        + Sync
        + 'static,
>;

pub struct Command {
    name: &'static str,
    create: CreateCommand,
    run: CommandRunFn,
}

impl Command {
    fn new<F, Fut>(name: &'static str, create: CreateCommand, run: F) -> Self
    where
        F: Fn(CommandContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        let run = Box::new(move |ctx| {
            Box::pin(run(ctx)) as Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + 'static>>
        });
        Self { name, create, run }
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn create(&self) -> CreateCommand {
        self.create.clone()
    }

    pub async fn run(&self, ctx: CommandContext) -> anyhow::Result<()> {
        (self.run)(ctx).await
    }
}

pub fn commands() -> Router {
    Router::new()
        .merge(hakan::commands())
        .merge(voice::commands())
}
