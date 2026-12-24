use std::path::PathBuf;
use std::sync::Arc;

use ort::environment::Environment;

use crate::config::SidecarConfig;
use crate::downloads::DownloadRegistry;
use crate::jobs::JobRegistry;
use crate::models::BackgroundModel;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<SidecarConfig>,
    pub http_client: reqwest::Client,
    pub downloads: DownloadRegistry,
    pub jobs: JobRegistry,
    pub job_lock: Arc<tokio::sync::Mutex<()>>,
    pub environment: Arc<Environment>,
}

impl AppState {
    pub async fn new(config: SidecarConfig) -> Result<Self, String> {
        let environment = ort::init()
            .with_name("rust-background-remover")
            .build()
            .map_err(|err| format!("failed to initialize ONNX Runtime: {err}"))?;

        let http_client = reqwest::Client::builder()
            .user_agent("ryoiki-tenkai-background-remover/0.1")
            .build()
            .map_err(|err| format!("failed to build HTTP client: {err}"))?;

        Ok(Self {
            config: Arc::new(config),
            http_client,
            downloads: DownloadRegistry::new(),
            jobs: JobRegistry::new(),
            job_lock: Arc::new(tokio::sync::Mutex::new(())),
            environment: Arc::new(environment),
        })
    }

    pub fn model_path(&self, model: BackgroundModel) -> PathBuf {
        self.config.models_dir.join(model.filename())
    }
}
