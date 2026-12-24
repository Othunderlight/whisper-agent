use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::jobs::CANCELLED_MESSAGE;
use crate::models::BackgroundModel;
use crate::onnx_patch;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadStatus {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadJobSnapshot {
    pub job_id: Uuid,
    pub model: BackgroundModel,
    pub status: DownloadStatus,
    pub stage: String,
    pub bytes_downloaded: u64,
    pub total_bytes: Option<u64>,
    pub progress: Option<f64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
struct DownloadJobRecord {
    model: BackgroundModel,
    status: DownloadStatus,
    stage: String,
    bytes_downloaded: u64,
    total_bytes: Option<u64>,
    error: Option<String>,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
struct DownloadStore {
    jobs: HashMap<Uuid, DownloadJobRecord>,
    active_by_model: HashMap<BackgroundModel, Uuid>,
}

impl DownloadStore {
    fn snapshot(&self, job_id: Uuid) -> Option<DownloadJobSnapshot> {
        let record = self.jobs.get(&job_id)?;
        let progress = if record.status == DownloadStatus::Completed {
            Some(1.0)
        } else {
            record
                .total_bytes
                .filter(|total| *total > 0)
                .map(|total| (record.bytes_downloaded as f64 / total as f64).clamp(0.0, 1.0))
        };
        Some(DownloadJobSnapshot {
            job_id,
            model: record.model,
            status: record.status,
            stage: record.stage.clone(),
            bytes_downloaded: record.bytes_downloaded,
            total_bytes: record.total_bytes,
            progress,
            error: record.error.clone(),
        })
    }
}

#[derive(Clone, Default)]
pub struct DownloadRegistry {
    inner: Arc<Mutex<DownloadStore>>,
}

impl DownloadRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn start_or_get_active(
        &self,
        model: BackgroundModel,
        download_url: String,
        destination: PathBuf,
        client: reqwest::Client,
    ) -> Result<DownloadJobSnapshot, String> {
        if let Some(size) = existing_valid_model_size(&destination).await {
            let job_id = Uuid::new_v4();
            let mut store = self.inner.lock().await;
            store.jobs.insert(
                job_id,
                DownloadJobRecord {
                    model,
                    status: DownloadStatus::Completed,
                    stage: "completed".to_string(),
                    bytes_downloaded: size,
                    total_bytes: Some(size),
                    error: None,
                    cancel: Arc::new(AtomicBool::new(false)),
                },
            );
            return store
                .snapshot(job_id)
                .ok_or_else(|| "failed to create completed download snapshot".to_string());
        }

        let (job_id, cancel, snapshot) = {
            let mut store = self.inner.lock().await;

            if let Some(existing_id) = store.active_by_model.get(&model).copied() {
                if let Some(existing) = store.jobs.get(&existing_id) {
                    if !matches!(
                        existing.status,
                        DownloadStatus::Completed
                            | DownloadStatus::Failed
                            | DownloadStatus::Cancelled
                    ) {
                        let snapshot = store
                            .snapshot(existing_id)
                            .ok_or_else(|| "active download job is missing".to_string())?;
                        return Ok(snapshot);
                    }
                }
                store.active_by_model.remove(&model);
            }

            let job_id = Uuid::new_v4();
            let cancel = Arc::new(AtomicBool::new(false));
            store.jobs.insert(
                job_id,
                DownloadJobRecord {
                    model,
                    status: DownloadStatus::Pending,
                    stage: "queued".to_string(),
                    bytes_downloaded: 0,
                    total_bytes: None,
                    error: None,
                    cancel: cancel.clone(),
                },
            );
            store.active_by_model.insert(model, job_id);
            let snapshot = store
                .snapshot(job_id)
                .ok_or_else(|| "failed to create download snapshot".to_string())?;
            (job_id, cancel, snapshot)
        };

        let registry = self.clone();
        tokio::spawn(async move {
            let result = registry
                .run_download_job(
                    job_id,
                    model,
                    download_url,
                    destination,
                    client,
                    cancel.clone(),
                )
                .await;

            match result {
                Ok(()) => registry.mark_completed(job_id).await,
                Err(error) => {
                    if cancel.load(Ordering::SeqCst) || error == CANCELLED_MESSAGE {
                        registry.mark_cancelled(job_id).await;
                    } else {
                        registry.mark_failed(job_id, error).await;
                    }
                }
            }
            registry.release_active(model, job_id).await;
        });

        Ok(snapshot)
    }

    pub async fn get_job(
        &self,
        model: BackgroundModel,
        job_id: Uuid,
    ) -> Option<DownloadJobSnapshot> {
        let store = self.inner.lock().await;
        let snapshot = store.snapshot(job_id)?;
        (snapshot.model == model).then_some(snapshot)
    }

    pub async fn get_active_job(&self, model: BackgroundModel) -> Option<DownloadJobSnapshot> {
        let store = self.inner.lock().await;
        let job_id = store.active_by_model.get(&model).copied()?;
        store.snapshot(job_id)
    }

    pub async fn cancel(
        &self,
        model: BackgroundModel,
        job_id: Uuid,
    ) -> Option<DownloadJobSnapshot> {
        let mut store = self.inner.lock().await;
        let record = store.jobs.get_mut(&job_id)?;
        if record.model != model {
            return None;
        }
        if matches!(
            record.status,
            DownloadStatus::Completed | DownloadStatus::Failed | DownloadStatus::Cancelled
        ) {
            return store.snapshot(job_id);
        }

        record.cancel.store(true, Ordering::SeqCst);
        if record.status == DownloadStatus::Pending {
            record.status = DownloadStatus::Cancelled;
            record.stage = "cancelled".to_string();
            record.error = None;
        }
        store.snapshot(job_id)
    }

    async fn run_download_job(
        &self,
        job_id: Uuid,
        model: BackgroundModel,
        download_url: String,
        destination: PathBuf,
        client: reqwest::Client,
        cancel: Arc<AtomicBool>,
    ) -> Result<(), String> {
        self.mark_running(job_id, "downloading").await?;

        if cancel.load(Ordering::SeqCst) {
            return Err(CANCELLED_MESSAGE.to_string());
        }

        if let Some(parent) = destination.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|err| format!("failed to create model directory: {err}"))?;
        }

        let filename = destination
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| "invalid destination model filename".to_string())?;
        let temp_path = destination.with_file_name(format!("{filename}.{job_id}.download"));
        let _ = tokio::fs::remove_file(&temp_path).await;

        let outcome: Result<(), String> = async {
            let response = client
                .get(&download_url)
                .send()
                .await
                .map_err(|err| format!("failed to request model download: {err}"))?;

            if !response.status().is_success() {
                return Err(format!(
                    "model download request failed with HTTP status {}",
                    response.status()
                ));
            }

            let total_bytes = response
                .content_length()
                .or_else(|| Some(model.expected_original_bytes()));
            self.set_progress(job_id, 0, total_bytes, "downloading")
                .await?;

            let mut stream = response.bytes_stream();
            let mut file = tokio::fs::File::create(&temp_path)
                .await
                .map_err(|err| format!("failed to create temporary model file: {err}"))?;
            let mut hasher = Sha256::new();
            let mut downloaded: u64 = 0;

            loop {
                if cancel.load(Ordering::SeqCst) {
                    return Err(CANCELLED_MESSAGE.to_string());
                }

                let next = tokio::time::timeout(Duration::from_millis(500), stream.next()).await;
                let chunk = match next {
                    Err(_) => continue,
                    Ok(None) => break,
                    Ok(Some(Ok(chunk))) => chunk,
                    Ok(Some(Err(err))) => {
                        return Err(format!("model download stream failed: {err}"));
                    }
                };

                file.write_all(&chunk)
                    .await
                    .map_err(|err| format!("failed to write model file: {err}"))?;
                hasher.update(&chunk);
                downloaded += chunk.len() as u64;
                self.set_progress(job_id, downloaded, total_bytes, "downloading")
                    .await?;
            }

            file.flush()
                .await
                .map_err(|err| format!("failed to flush downloaded model: {err}"))?;
            file.sync_all()
                .await
                .map_err(|err| format!("failed to sync downloaded model: {err}"))?;
            drop(file);

            if cancel.load(Ordering::SeqCst) {
                return Err(CANCELLED_MESSAGE.to_string());
            }

            if !BackgroundModel::is_valid_model_file_len(downloaded) {
                return Err(format!(
                    "downloaded model is too small ({downloaded} bytes); expected at least {} bytes",
                    200 * 1024 * 1024
                ));
            }

            if model.is_default_url(&download_url) {
                if let Some(expected) = model.expected_original_sha256() {
                    let actual = format!("{:x}", hasher.finalize());
                    if actual != expected {
                        return Err(format!(
                            "downloaded model checksum mismatch (expected {expected}, got {actual})"
                        ));
                    }
                }
            }

            self.set_stage(job_id, "patching").await?;

            let patch_src = temp_path.clone();
            let patch_dst = destination.clone();
            let stats =
                tokio::task::spawn_blocking(move || onnx_patch::patch_model_file(&patch_src, &patch_dst, model))
                    .await
                    .map_err(|err| format!("model preparation task failed: {err}"))??;
            tracing::info!(
                layers = stats.layers,
                nodes = stats.nodes,
                "prepared GPU-compatible BEN3 model graph"
            );

            if cancel.load(Ordering::SeqCst) {
                let _ = tokio::fs::remove_file(&destination).await;
                return Err(CANCELLED_MESSAGE.to_string());
            }

            Ok(())
        }
        .await;

        let _ = tokio::fs::remove_file(&temp_path).await;
        outcome
    }

    async fn mark_running(&self, job_id: Uuid, stage: &str) -> Result<(), String> {
        let mut store = self.inner.lock().await;
        let job = store
            .jobs
            .get_mut(&job_id)
            .ok_or_else(|| "download job not found".to_string())?;
        job.status = DownloadStatus::Running;
        job.stage = stage.to_string();
        job.error = None;
        Ok(())
    }

    async fn set_stage(&self, job_id: Uuid, stage: &str) -> Result<(), String> {
        let mut store = self.inner.lock().await;
        let job = store
            .jobs
            .get_mut(&job_id)
            .ok_or_else(|| "download job not found".to_string())?;
        job.stage = stage.to_string();
        Ok(())
    }

    async fn set_progress(
        &self,
        job_id: Uuid,
        downloaded: u64,
        total_bytes: Option<u64>,
        stage: &str,
    ) -> Result<(), String> {
        let mut store = self.inner.lock().await;
        let job = store
            .jobs
            .get_mut(&job_id)
            .ok_or_else(|| "download job not found".to_string())?;
        job.bytes_downloaded = downloaded;
        job.total_bytes = total_bytes;
        job.stage = stage.to_string();
        Ok(())
    }

    async fn mark_completed(&self, job_id: Uuid) {
        let mut store = self.inner.lock().await;
        if let Some(job) = store.jobs.get_mut(&job_id) {
            job.status = DownloadStatus::Completed;
            job.stage = "completed".to_string();
            job.error = None;
            if let Some(total) = job.total_bytes {
                job.bytes_downloaded = total;
            }
        }
    }

    async fn mark_failed(&self, job_id: Uuid, error: String) {
        let mut store = self.inner.lock().await;
        if let Some(job) = store.jobs.get_mut(&job_id) {
            job.status = DownloadStatus::Failed;
            job.stage = "failed".to_string();
            job.error = Some(error);
        }
    }

    async fn mark_cancelled(&self, job_id: Uuid) {
        let mut store = self.inner.lock().await;
        if let Some(job) = store.jobs.get_mut(&job_id) {
            job.status = DownloadStatus::Cancelled;
            job.stage = "cancelled".to_string();
            job.error = None;
        }
    }

    async fn release_active(&self, model: BackgroundModel, job_id: Uuid) {
        let mut store = self.inner.lock().await;
        if store.active_by_model.get(&model).copied() == Some(job_id) {
            store.active_by_model.remove(&model);
        }
    }
}

pub async fn existing_valid_model_size(path: &Path) -> Option<u64> {
    let metadata = tokio::fs::metadata(path).await.ok()?;
    if !metadata.is_file() {
        return None;
    }
    let size = metadata.len();
    BackgroundModel::is_valid_model_file_len(size).then_some(size)
}

pub async fn remove_model_files(path: &Path) {
    let _ = tokio::fs::remove_file(path).await;
    if let Some(parent) = path.parent() {
        let filename = match path.file_name().and_then(|name| name.to_str()) {
            Some(name) => name.to_string(),
            None => return,
        };
        let prefix = format!("{filename}.");
        if let Ok(mut entries) = tokio::fs::read_dir(parent).await {
            while let Ok(Some(entry)) = entries.next_entry().await {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with(&prefix)
                    && (name.ends_with(".download")
                        || name.ends_with(".patch.tmp")
                        || name.ends_with(".tmp"))
                {
                    let _ = tokio::fs::remove_file(entry.path()).await;
                }
            }
        }
    }
}
