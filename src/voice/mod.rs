use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context as _, ensure};
use dashmap::DashMap;
use parking_lot::Mutex;
use serenity::{
    all::{ChannelId, GuildId, UserId},
    async_trait,
};
use songbird::{Event, EventContext, EventHandler, Songbird, tracks::Track};
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

use crate::voice::transcribe::Transcriber;

pub mod chat;
pub mod transcribe;

// how long a user must be silent before we transcribe their speech
const SILENCE_DURATION_THRESHOLD: Duration = Duration::from_millis(400);
const MIN_AUDIO_LENGTH: Duration = Duration::from_millis(500);
const MAX_BUFFER_SIZE: usize = 10 * 1024 * 1024; // 10 MB

#[derive(Debug, Clone)]
pub struct Voice {
    songbird: Arc<Songbird>,
    sessions: Arc<DashMap<GuildId, Arc<Mutex<Session>>>>,
    transcriber: Arc<Transcriber>,
}

#[derive(Debug)]
struct Session {
    guild_id: GuildId,
    channel_id: ChannelId,
    speakers: HashMap<u32, Speaker>,
    sender: mpsc::Sender<(Option<UserId>, String)>,
}

#[derive(Debug)]
struct Speaker {
    user_id: Option<UserId>,
    buffer: Vec<i16>,
    last_spoke: Option<Instant>,
    started_speaking: Option<Instant>,
}

type SharedCall = Arc<tokio::sync::Mutex<songbird::Call>>;
type SharedSession = Arc<Mutex<Session>>;

impl Voice {
    pub fn new(songbird: Arc<Songbird>, transcriber: Arc<Transcriber>) -> Self {
        Self {
            songbird,
            sessions: Arc::new(DashMap::new()),
            transcriber,
        }
    }

    fn session(&self, guild_id: GuildId) -> Option<(SharedSession, SharedCall)> {
        let session = self.sessions.get(&guild_id)?.clone();
        let call = self.songbird.get(guild_id)?;
        Some((session, call))
    }

    fn session_or_err(&self, guild_id: GuildId) -> anyhow::Result<(SharedSession, SharedCall)> {
        self.session(guild_id).context("not in a voice channel")
    }

    pub(crate) async fn start_session(
        &self,
        guild_id: GuildId,
        channel_id: ChannelId,
    ) -> anyhow::Result<mpsc::Receiver<(Option<UserId>, String)>> {
        ensure!(
            self.session(guild_id).is_none(),
            "already in a voice channel"
        );

        let call = self.songbird.join(guild_id, channel_id).await?;

        let (sender, receiver) = mpsc::channel(100);

        let session = Arc::new(Mutex::new(Session {
            guild_id,
            channel_id,
            speakers: HashMap::new(),
            sender,
        }));

        {
            let mut lock = call.lock().await;
            let handler =
                VoiceEventHandler::new(session.clone(), call.clone(), self.transcriber.clone());
            lock.add_global_event(
                songbird::Event::Core(songbird::CoreEvent::DriverConnect),
                handler.clone(),
            );
            lock.add_global_event(
                songbird::Event::Core(songbird::CoreEvent::SpeakingStateUpdate),
                handler.clone(),
            );
            lock.add_global_event(
                songbird::Event::Core(songbird::CoreEvent::VoiceTick),
                handler.clone(),
            );
            lock.add_global_event(
                songbird::Event::Core(songbird::CoreEvent::ClientDisconnect),
                handler,
            );
        }

        self.sessions.insert(guild_id, session);

        Ok(receiver)
    }

    pub(crate) async fn play(&self, guild_id: GuildId, bytes: &'static [u8]) -> anyhow::Result<()> {
        let (_, call) = self.session_or_err(guild_id)?;

        {
            let mut lock = call.lock().await;
            lock.stop();
            lock.play(Track::new(bytes.into()));
        }

        Ok(())
    }

    pub(crate) async fn stop(&self, guild_id: GuildId) -> anyhow::Result<()> {
        let (_, call) = self.session_or_err(guild_id)?;

        {
            let mut lock = call.lock().await;
            lock.stop();
        }

        Ok(())
    }

    pub(crate) async fn end_session(&self, guild_id: GuildId) -> anyhow::Result<()> {
        let (_, call) = self.session_or_err(guild_id)?;

        {
            let mut lock = call.lock().await;
            lock.remove_all_global_events();
            lock.leave()
                .await
                .context("failed to leave voice channel")?;
        }

        self.sessions.remove(&guild_id);

        Ok(())
    }
}

impl Session {
    fn speaker_by_ssrc_mut(&mut self, ssrc: u32) -> &mut Speaker {
        self.speakers.entry(ssrc).or_insert_with(|| Speaker::new())
    }
}

impl Speaker {
    fn new() -> Self {
        Self {
            user_id: None,
            buffer: Vec::new(),
            last_spoke: None,
            started_speaking: None,
        }
    }

    fn should_transcribe(&self) -> bool {
        if self.buffer.is_empty() {
            return false;
        }

        match (self.last_spoke, self.started_speaking) {
            (Some(last_spoke), Some(started_speaking)) => {
                let silence_duration = last_spoke.elapsed();
                let audio_length = last_spoke.duration_since(started_speaking);

                silence_duration > SILENCE_DURATION_THRESHOLD && audio_length > MIN_AUDIO_LENGTH
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone)]
struct VoiceEventHandler {
    transcriber: Arc<Transcriber>,
    session: SharedSession,
    call: SharedCall,
}

impl VoiceEventHandler {
    fn new(session: SharedSession, call: SharedCall, transcriber: Arc<Transcriber>) -> Self {
        Self {
            session,
            call,
            transcriber,
        }
    }
}

#[async_trait]
impl EventHandler for VoiceEventHandler {
    async fn act(&self, ctx: &EventContext<'_>) -> Option<Event> {
        match ctx {
            EventContext::DriverConnect(_) => {
                info!("connected to voice channel");
            }
            EventContext::SpeakingStateUpdate(event) => {
                let Some(user_id) = event.user_id else {
                    warn!(
                        ssrc = event.ssrc,
                        "received SpeakingStateUpdate with no user_id",
                    );
                    return None;
                };

                let user_id = UserId::new(user_id.0);

                let mut session_lock = self.session.lock();
                session_lock.speaker_by_ssrc_mut(event.ssrc).user_id = Some(user_id);

                debug!(
                    %user_id,
                    ssrc = event.ssrc,
                    "received SpeakingStateUpdate for user"
                );
            }
            EventContext::ClientDisconnect(event) => {
                let user_id = UserId::new(event.user_id.0);

                let mut session_lock = self.session.lock();

                session_lock
                    .speakers
                    .retain(|_, speaker| speaker.user_id != Some(user_id));
            }
            EventContext::VoiceTick(event) => {
                let mut session_lock = self.session.lock();

                for ssrc in &event.silent {
                    if !session_lock.speaker_by_ssrc_mut(*ssrc).should_transcribe() {
                        continue;
                    }

                    let sender = session_lock.sender.clone();
                    let speaker = session_lock.speaker_by_ssrc_mut(*ssrc);

                    debug!(ssrc, "transcribing audio for user");
                    transcribe_audio(speaker, sender, self.transcriber.clone());
                }

                for (ssrc, data) in &event.speaking {
                    let speaker = session_lock.speaker_by_ssrc_mut(*ssrc);

                    speaker.last_spoke = Some(Instant::now());
                    if speaker.started_speaking.is_none() {
                        speaker.started_speaking = Some(Instant::now());
                    }

                    let Some(audio) = &data.decoded_voice else {
                        warn!(ssrc, "received VoiceTick with no decoded audio");
                        continue;
                    };

                    if speaker.buffer.len() + audio.len() > MAX_BUFFER_SIZE {
                        warn!(
                            ssrc,
                            buffer_len = speaker.buffer.len(),
                            audio_len = audio.len(),
                            "user buffer exceeded maximum size, clearing buffer"
                        );
                        speaker.buffer.clear();
                    }
                    speaker.buffer.extend(audio);
                }
            }
            _ => {}
        }

        None
    }
}

fn transcribe_audio(
    user: &mut Speaker,
    sender: mpsc::Sender<(Option<UserId>, String)>,
    transcriber: Arc<Transcriber>,
) {
    if user.buffer.is_empty() {
        return;
    }

    user.started_speaking = None;

    let raw_buffer = std::mem::take(&mut user.buffer);
    let speaker_id = user.user_id;

    tokio::task::spawn_blocking(move || {
        let mut converted = vec![0.0f32; raw_buffer.len()];

        if let Err(err) = whisper_rs::convert_integer_to_float_audio(&raw_buffer, &mut converted) {
            warn!(error = %err, "failed to convert audio for user");
            return;
        }

        let res = transcriber.transcribe(&converted);

        match res {
            Ok(text) => {
                if let Some(text) = text
                    && !text.is_empty()
                {
                    debug!(%text, "transcribed audio for user");

                    sender.blocking_send((speaker_id, text)).ok();
                } else {
                    debug!("transcribed audio for user, but no text was detected");
                }
            }
            Err(err) => {
                warn!(error = %err, "failed to transcribe audio for user");
            }
        }
    });
}
