use std::{env, sync::Arc};

use grimstabot::hakan;
use itertools::Itertools;
use serenity::all::GatewayIntents;
use songbird::{
    SerenityInit,
    driver::{Channels, DecodeConfig, DecodeMode, SampleRate},
};
use sqlx::PgPool;
use tracing::info;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();

    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    let db_url = env::var("DATABASE_URL").expect("DATABASE_URL must be set");

    info!(db_url, "connecting to database");

    let db = PgPool::connect(&db_url)
        .await
        .expect("failed to connect to database");

    sqlx::migrate!()
        .run(&db)
        .await
        .expect("failed to run database migrations");

    let http = reqwest::Client::builder()
        .user_agent(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:137.0) Gecko/20100101 Firefox/137.0",
        )
        .build()
        .expect("failed to build reqwest");

    let storage =
        grimstabot::storage::Client::from_env().expect("failed to create S3 storage client");

    let songbird =
        songbird::Songbird::serenity_from_config(songbird::Config::default().decode_mode(
            DecodeMode::Decode(DecodeConfig::new(Channels::Mono, SampleRate::Hz16000)),
        ));

    let transcriber = grimstabot::voice::transcribe::Transcriber::load(
        &env::var("WHISPER_MODEL_PATH").expect("WHISPER_MODEL_PATH must be set"),
        &env::var("VAD_MODEL_PATH").expect("VAD_MODEL_PATH must be set"),
    )
    .expect("failed to load whisper model");

    let voice = grimstabot::voice::Voice::new(songbird.clone(), Arc::new(transcriber));
    let chat = grimstabot::voice::chat::Chat::create(
        http.clone(),
        env::var("DEEPSEEK_API_KEY").expect("DEEPSEEK_API_KEY must be set"),
    )
    .expect("failed to create chat client");

    let state = grimstabot::AppState::new(db, storage, http, voice, chat);

    if env::args().nth(1).as_deref() == Some("--test") {
        let report = hakan::create_report(&state).await.unwrap();
        let last_report = hakan::db::last_products(&state).await.unwrap();
        hakan::save_report(&report, &state).await.unwrap();
        //hakan::plot::create_by_store(&state, true).await.unwrap();

        hakan::plot::create_by_store(&state, true).await.unwrap();
        let last_total_price: f64 = last_report.iter().map(|(_, product)| product.price).sum();

        let cheapest_products = report.cheapest().collect_vec();
        let total_price: f64 = cheapest_products
            .iter()
            .map(|(_, _, product)| product.price)
            .sum();

        dbg!(last_total_price, cheapest_products, total_price);
    } else {
        let bot = grimstabot::Bot::new(state);

        let token = env::var("DISCORD_TOKEN").expect("DISCORD_TOKEN must be set");
        let intents = GatewayIntents::non_privileged()
            | GatewayIntents::GUILD_VOICE_STATES
            | GatewayIntents::MESSAGE_CONTENT;

        let mut client = serenity::Client::builder(token, intents)
            .event_handler(bot)
            .register_songbird_with(songbird)
            .await
            .expect("error while starting client");

        client.start().await.unwrap()
    }
}
