use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperVadParams,
};

#[derive(Debug)]
pub struct Transcriber {
    ctx: WhisperContext,
    vad_params: WhisperVadParams,
    vad_model_path: Option<String>,
}

const BAN_LIST: &[&str] = &[
    "Tack till elever och personal vid Säkerhetssäkerheten.",
    "Textning.nu",
    "Tack till elever och personal vid Värmland.",
];

impl Transcriber {
    pub fn load(model_path: &str, vad_model_path: &str) -> anyhow::Result<Self> {
        let ctx = WhisperContext::new_with_params(model_path, WhisperContextParameters::default())?;
        let vad_params = WhisperVadParams::default();
        Ok(Self {
            ctx,
            vad_params,
            vad_model_path: Some(vad_model_path.to_string()),
        })
    }

    pub fn transcribe(&self, audio_16k: &[f32]) -> anyhow::Result<Option<String>> {
        let mut state = self.ctx.create_state()?;

        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(Some("sv")); // auto-detect
        params.set_print_progress(false);
        params.set_print_special(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        params.set_translate(false);
        params.set_vad_params(self.vad_params);
        params.set_vad_model_path(self.vad_model_path.as_deref());
        params.enable_vad(true);

        state.full(params, audio_16k)?;

        let mut text = String::new();
        for segment in state.as_iter() {
            text.push_str(&segment.to_str_lossy()?);
        }

        if BAN_LIST.iter().any(|ban| text.trim() == *ban) {
            return Ok(None);
        }

        Ok(Some(text))
    }
}
