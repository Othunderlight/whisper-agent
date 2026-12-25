use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use flate2::write::GzDecoder;
use futures_util::StreamExt;
use serde::Serialize;
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::models::LocalModel;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadJobStatus {
    Pending,
    Running,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadJobSnapshot {
    pub job_id: Uuid,
    pub model: LocalModel,
    pub status: DownloadJobStatus,
    pub bytes_downloaded: u64,
    pub total_bytes: Option<u64>,
    pub progress: Option<f64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
struct DownloadJobRecord {
    model: LocalModel,
    status: DownloadJobStatus,
    bytes_downloaded: u64,
    total_bytes: Option<u64>,
    error: Option<String>,
}

#[derive(Default)]
struct DownloadStore {
    jobs: HashMap<Uuid, DownloadJobRecord>,
    active_by_model: HashMap<LocalModel, Uuid>,
}

#[derive(Clone, Default)]
pub struct DownloadRegistry {
    inner: Arc<Mutex<DownloadStore>>,
}

#[derive(Debug, Clone)]
pub struct DownloadTarget {
    pub destination: PathBuf,
    pub url: String,
    pub gzip: bool,
}

impl DownloadRegistry {
    pub async fn start_or_get_active(
        &self,
        model: LocalModel,
        targets: Vec<DownloadTarget>,
        client: reqwest::Client,
    ) -> Result<DownloadJobSnapshot, String> {
        if let Some(existing_size) = existing_model_files_size(&targets).await {
            let job_id = Uuid::new_v4();
            let mut store = self.inner.lock().await;
            store.jobs.insert(
                job_id,
                DownloadJobRecord {
                    model,
                    status: DownloadJobStatus::Completed,
                    bytes_downloaded: existing_size,
                    total_bytes: Some(existing_size),
                    error: None,
                },
            );

            return store
                .snapshot(job_id)
                .ok_or_else(|| "failed to create completed job snapshot".to_string());
        }

        let (job_id, snapshot) = {
            let mut store = self.inner.lock().await;

            if let Some(existing_id) = store.active_by_model.get(&model).copied() {
                let existing = store
                    .snapshot(existing_id)
                    .ok_or_else(|| "active download job is missing".to_string())?;
                return Ok(existing);
            }

            let job_id = Uuid::new_v4();
            store.jobs.insert(
                job_id,
                DownloadJobRecord {
                    model,
                    status: DownloadJobStatus::Pending,
                    bytes_downloaded: 0,
                    total_bytes: None,
                    error: None,
                },
            );
            store.active_by_model.insert(model, job_id);

            let snapshot = store
                .snapshot(job_id)
                .ok_or_else(|| "failed to create job snapshot".to_string())?;

            (job_id, snapshot)
        };

        let registry = self.clone();
        tokio::spawn(async move {
            if let Err(err) = registry
                .run_download_job(job_id, model, targets, client)
                .await
            {
                let _ = registry.mark_failed(job_id, model, err).await;
            }
        });

        Ok(snapshot)
    }

    pub async fn get_job(&self, model: LocalModel, job_id: Uuid) -> Option<DownloadJobSnapshot> {
        let store = self.inner.lock().await;
        let snapshot = store.snapshot(job_id)?;
        if snapshot.model == model {
            Some(snapshot)
        } else {
            None
        }
    }

    pub async fn get_active_job(&self, model: LocalModel) -> Option<DownloadJobSnapshot> {
        let store = self.inner.lock().await;
        let job_id = store.active_by_model.get(&model).copied()?;
        store.snapshot(job_id)
    }

    async fn run_download_job(
        &self,
        job_id: Uuid,
        model: LocalModel,
        targets: Vec<DownloadTarget>,
        client: reqwest::Client,
    ) -> Result<(), String> {
        self.mark_running(job_id).await?;

        let mut accum_downloaded: u64 = 0;
        let mut accum_total: Option<u64> = Some(0);

        for target in targets {
            let (downloaded, total) = self
                .download_target(job_id, &target, &client, accum_downloaded, accum_total)
                .await?;

            accum_downloaded += downloaded;
            accum_total = match (accum_total, total) {
                (Some(accum), Some(current)) => Some(accum + current),
                _ => None,
            };
            self.set_progress(job_id, accum_downloaded, accum_total).await?;
        }

        self.mark_completed(job_id, model, accum_downloaded, accum_total)
            .await
    }

    async fn download_target(
        &self,
        job_id: Uuid,
        target: &DownloadTarget,
        client: &reqwest::Client,
        prior_downloaded: u64,
        prior_total: Option<u64>,
    ) -> Result<(u64, Option<u64>), String> {
        if let Some(parent) = target.destination.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|err| format!("failed to create model directory: {err}"))?;
        }

        let filename = target
            .destination
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| "invalid destination filename".to_string())?;

        let temp_path = target
            .destination
            .with_file_name(format!("{filename}.{job_id}.download"));

        let _ = tokio::fs::remove_file(&temp_path).await;

        let result: Result<(u64, Option<u64>), String> = async {
            let response = client
                .get(&target.url)
                .send()
                .await
                .map_err(|err| format!("failed to request model download: {err}"))?;

            if !response.status().is_success() {
                return Err(format!(
                    "model download request failed with status {}",
                    response.status()
                ));
            }

            let total_bytes = response.content_length();
            self.set_progress(
                job_id,
                prior_downloaded,
                combine_total(prior_total, total_bytes),
            )
            .await?;

            let mut stream = response.bytes_stream();
            let mut downloaded: u64 = 0;

            if target.gzip {
                let mut decoder = GzDecoder::new(std::fs::File::create(&temp_path)
                    .map_err(|err| format!("failed to create temporary model file: {err}"))?);

                while let Some(item) = stream.next().await {
                    let chunk = item.map_err(|err| format!("download stream failed: {err}"))?;
                    std::io::Write::write_all(&mut decoder, &chunk)
                        .map_err(|err| format!("failed to write model file: {err}"))?;
                    downloaded += chunk.len() as u64;
                    self.set_progress(
                        job_id,
                        prior_downloaded + downloaded,
                        combine_total(prior_total, total_bytes),
                    )
                    .await?;
                }

                let file = decoder
                    .finish()
                    .map_err(|err| format!("failed to finish model file: {err}"))?;
                file.sync_all()
                    .map_err(|err| format!("failed to sync model file: {err}"))?;
            } else {
                let mut file = tokio::fs::File::create(&temp_path)
                    .await
                    .map_err(|err| format!("failed to create temporary model file: {err}"))?;

                while let Some(item) = stream.next().await {
                    let chunk = item.map_err(|err| format!("download stream failed: {err}"))?;
                    file.write_all(&chunk)
                        .await
                        .map_err(|err| format!("failed to write model file: {err}"))?;
                    downloaded += chunk.len() as u64;
                    self.set_progress(
                        job_id,
                        prior_downloaded + downloaded,
                        combine_total(prior_total, total_bytes),
                    )
                    .await?;
                }

                file.flush()
                    .await
                    .map_err(|err| format!("failed to flush model file: {err}"))?;
                file.sync_all()
                    .await
                    .map_err(|err| format!("failed to sync model file: {err}"))?;
            }

            if target.destination.exists() {
                tokio::fs::remove_file(&target.destination)
                    .await
                    .map_err(|err| format!("failed to replace existing model file: {err}"))?;
            }

            tokio::fs::rename(&temp_path, &target.destination)
                .await
                .map_err(|err| format!("failed to finalize model file: {err}"))?;

            Ok((downloaded, total_bytes))
        }
        .await;

        if let Err(err) = result {
            let _ = tokio::fs::remove_file(&temp_path).await;
            return Err(err);
        }

        result
    }

    async fn mark_running(&self, job_id: Uuid) -> Result<(), String> {
        let mut store = self.inner.lock().await;
        let job = store
            .jobs
            .get_mut(&job_id)
            .ok_or_else(|| "download job not found".to_string())?;

        job.status = DownloadJobStatus::Running;
        job.error = None;
        Ok(())
    }

    async fn set_progress(
        &self,
        job_id: Uuid,
        downloaded: u64,
        total_bytes: Option<u64>,
    ) -> Result<(), String> {
        let mut store = self.inner.lock().await;
        let job = store
            .jobs
            .get_mut(&job_id)
            .ok_or_else(|| "download job not found".to_string())?;

        job.bytes_downloaded = downloaded;
        job.total_bytes = total_bytes;
        Ok(())
    }

    async fn mark_completed(
        &self,
        job_id: Uuid,
        model: LocalModel,
        downloaded: u64,
        total_bytes: Option<u64>,
    ) -> Result<(), String> {
        let mut store = self.inner.lock().await;
        let job = store
            .jobs
            .get_mut(&job_id)
            .ok_or_else(|| "download job not found".to_string())?;

        job.status = DownloadJobStatus::Completed;
        job.bytes_downloaded = downloaded;
        job.total_bytes = total_bytes.or(Some(downloaded));
        job.error = None;
        store.active_by_model.remove(&model);

        Ok(())
    }

    async fn mark_failed(
        &self,
        job_id: Uuid,
        model: LocalModel,
        error_message: String,
    ) -> Result<(), String> {
        let mut store = self.inner.lock().await;
        if let Some(job) = store.jobs.get_mut(&job_id) {
            job.status = DownloadJobStatus::Failed;
            job.error = Some(error_message);
        }
        store.active_by_model.remove(&model);
        Ok(())
    }
}

fn combine_total(prior: Option<u64>, current: Option<u64>) -> Option<u64> {
    match (prior, current) {
        (Some(accum), Some(extra)) => Some(accum + extra),
        _ => None,
    }
}

impl DownloadStore {
    fn snapshot(&self, job_id: Uuid) -> Option<DownloadJobSnapshot> {
        let job = self.jobs.get(&job_id)?;
        let progress = match job.total_bytes {
            Some(total) if total > 0 => Some((job.bytes_downloaded as f64 / total as f64).min(1.0)),
            Some(_) => Some(1.0),
            None => None,
        };

        Some(DownloadJobSnapshot {
            job_id,
            model: job.model,
            status: job.status,
            bytes_downloaded: job.bytes_downloaded,
            total_bytes: job.total_bytes,
            progress,
            error: job.error.clone(),
        })
    }
}

async fn existing_model_files_size(targets: &[DownloadTarget]) -> Option<u64> {
    let mut total: u64 = 0;
    for target in targets {
        match tokio::fs::metadata(&target.destination).await {
            Ok(metadata) if metadata.is_file() && metadata.len() > 0 => {
                total += metadata.len();
            }
            _ => return None,
        }
    }
    Some(total)
}
