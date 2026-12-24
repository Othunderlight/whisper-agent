use std::path::PathBuf;

use crate::config::SidecarConfig;
use crate::downloads::DownloadRegistry;
use crate::models::LocalModel;
use crate::streaming_sessions::TranscriptionSessionRegistry;
use crate::transcription::TranscriptionEngine;

#[derive(Clone)]
pub struct AppState {
    pub config: SidecarConfig,
    pub downloads: DownloadRegistry,
    pub transcription_sessions: TranscriptionSessionRegistry,
    pub http_client: reqwest::Client,
    pub transcriber: TranscriptionEngine,
}

impl AppState {
    pub fn new(config: SidecarConfig) -> Result<Self, String> {
        let http_client = reqwest::Client::builder()
            .user_agent("ryoiki-tenkai-rust-transcription/0.1")
            .build()
            .map_err(|err| format!("failed to initialize http client: {err}"))?;

        Ok(Self {
            transcriber: TranscriptionEngine::new(config.mode),
            config,
            downloads: DownloadRegistry::default(),
            transcription_sessions: TranscriptionSessionRegistry::default(),
            http_client,
        })
    }

    pub fn model_dir(&self, model: LocalModel) -> PathBuf {
        match model.subdir() {
            Some(subdir) => self.config.models_dir.join(subdir),
            None => self.config.models_dir.clone(),
        }
    }

    pub fn model_path(&self, model: LocalModel) -> PathBuf {
        self.model_dir(model).join(model.primary_filename())
    }
}
