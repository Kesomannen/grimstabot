use std::{collections::HashMap, sync::Arc};

use serenity::all::VoiceStateUpdateEvent;
use songbird::{Event, EventContext, EventHandler};
use tokio::sync::Mutex;

#[derive(Clone, Default)]
struct Receiver {
    ssrc_to_user: Arc<Mutex<HashMap<u32, u64>>>,
}

impl EventHandler<VoiceStateUpdateEvent> for Receiver {
    async fn act(&self, ctx: &EventContext<'_>) -> Option<Event> {}
}
