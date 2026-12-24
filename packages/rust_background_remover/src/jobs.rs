use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use uuid::Uuid;

use crate::models::BackgroundModel;
use crate::state::AppState;

pub const CANCELLED_MESSAGE: &str = "Processing was cancelled";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobKind {
    Image,
    Video,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum JobStatus {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl JobStatus {
    fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobSnapshot {
    pub job_id: Uuid,
    pub kind: JobKind,
    pub status: JobStatus,
    pub stage: String,
    pub progress: Option<f64>,
    pub frame: Option<u64>,
    pub total_frames: Option<u64>,
    pub output_path: Option<String>,
    pub error: Option<String>,
}

struct JobRecord {
    kind: JobKind,
    status: JobStatus,
    stage: String,
    progress: Option<f64>,
    frame: Option<u64>,
    total_frames: Option<u64>,
    output_path: Option<String>,
    error: Option<String>,
    cancel: Arc<AtomicBool>,
    pids: Arc<Mutex<Vec<u32>>>,
}

impl JobRecord {
    fn snapshot(&self, job_id: Uuid) -> JobSnapshot {
        JobSnapshot {
            job_id,
            kind: self.kind,
            status: self.status,
            stage: self.stage.clone(),
            progress: self.progress,
            frame: self.frame,
            total_frames: self.total_frames,
            output_path: self.output_path.clone(),
            error: self.error.clone(),
        }
    }
}

#[derive(Default)]
struct JobMap {
    jobs: HashMap<Uuid, JobRecord>,
    order: VecDeque<Uuid>,
}

#[derive(Clone, Default)]
pub struct JobRegistry {
    inner: Arc<Mutex<JobMap>>,
}

#[derive(Clone)]
pub struct JobControl {
    registry: JobRegistry,
    job_id: Uuid,
    cancel: Arc<AtomicBool>,
    pids: Arc<Mutex<Vec<u32>>>,
}

impl JobRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    fn create(&self, kind: JobKind, output_path: Option<String>) -> (JobControl, JobSnapshot) {
        let job_id = Uuid::new_v4();
        let cancel = Arc::new(AtomicBool::new(false));
        let pids = Arc::new(Mutex::new(Vec::new()));
        let record = JobRecord {
            kind,
            status: JobStatus::Pending,
            stage: "queued".to_string(),
            progress: Some(0.0),
            frame: None,
            total_frames: None,
            output_path,
            error: None,
            cancel: cancel.clone(),
            pids: pids.clone(),
        };
        let snapshot = record.snapshot(job_id);

        if let Ok(mut map) = self.inner.lock() {
            while map.jobs.len() >= 128 {
                let Some(oldest) = map.order.pop_front() else {
                    break;
                };
                let removable = map
                    .jobs
                    .get(&oldest)
                    .map(|job| job.status.is_terminal())
                    .unwrap_or(true);
                if removable {
                    map.jobs.remove(&oldest);
                } else {
                    map.order.push_back(oldest);
                    break;
                }
            }
            map.jobs.insert(job_id, record);
            map.order.push_back(job_id);
        }

        let control = JobControl {
            registry: self.clone(),
            job_id,
            cancel,
            pids,
        };
        (control, snapshot)
    }

    pub fn get(&self, job_id: Uuid) -> Option<JobSnapshot> {
        let map = self.inner.lock().ok()?;
        map.jobs.get(&job_id).map(|record| record.snapshot(job_id))
    }

    pub fn cancel(&self, job_id: Uuid) -> Option<JobSnapshot> {
        let (snapshot, pids) = {
            let mut map = self.inner.lock().ok()?;
            let record = map.jobs.get_mut(&job_id)?;
            if record.status.is_terminal() {
                return Some(record.snapshot(job_id));
            }

            record.cancel.store(true, Ordering::SeqCst);
            if record.status == JobStatus::Pending {
                record.status = JobStatus::Cancelled;
                record.stage = "cancelled".to_string();
                record.error = None;
            }
            let pids = record
                .pids
                .lock()
                .map(|guard| guard.clone())
                .unwrap_or_default();
            (record.snapshot(job_id), pids)
        };

        for pid in pids {
            terminate_pid(pid);
        }

        Some(snapshot)
    }
}

impl JobControl {
    pub fn job_id(&self) -> Uuid {
        self.job_id
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn register_pid(&self, pid: u32) {
        if let Ok(mut pids) = self.pids.lock() {
            pids.push(pid);
        }
    }

    pub fn clear_pids(&self) {
        if let Ok(mut pids) = self.pids.lock() {
            pids.clear();
        }
    }

    pub fn set_running(&self, stage: &str, progress: Option<f64>) {
        let Ok(mut map) = self.registry.inner.lock() else {
            return;
        };
        let Some(record) = map.jobs.get_mut(&self.job_id) else {
            return;
        };
        if record.status == JobStatus::Cancelled || record.cancel.load(Ordering::SeqCst) {
            return;
        }
        record.status = JobStatus::Running;
        record.stage = stage.to_string();
        record.progress = progress;
        record.error = None;
    }

    pub fn set_stage(&self, stage: &str, progress: Option<f64>) {
        let Ok(mut map) = self.registry.inner.lock() else {
            return;
        };
        let Some(record) = map.jobs.get_mut(&self.job_id) else {
            return;
        };
        if record.status.is_terminal() {
            return;
        }
        record.stage = stage.to_string();
        if progress.is_some() {
            record.progress = progress;
        }
    }

    pub fn set_total_frames(&self, total_frames: Option<u64>) {
        let Ok(mut map) = self.registry.inner.lock() else {
            return;
        };
        let Some(record) = map.jobs.get_mut(&self.job_id) else {
            return;
        };
        record.total_frames = total_frames;
    }

    pub fn set_frame(&self, frame: u64, total_frames: Option<u64>, progress: Option<f64>) {
        let Ok(mut map) = self.registry.inner.lock() else {
            return;
        };
        let Some(record) = map.jobs.get_mut(&self.job_id) else {
            return;
        };
        if record.status.is_terminal() {
            return;
        }
        record.frame = Some(frame);
        record.total_frames = total_frames;
        if progress.is_some() {
            record.progress = progress;
        }
    }

    pub fn mark_completed(&self) {
        let Ok(mut map) = self.registry.inner.lock() else {
            return;
        };
        let Some(record) = map.jobs.get_mut(&self.job_id) else {
            return;
        };
        if record.status == JobStatus::Cancelled {
            return;
        }
        record.status = JobStatus::Completed;
        record.stage = "completed".to_string();
        record.progress = Some(1.0);
        record.error = None;
    }

    pub fn mark_failed(&self, error: String) {
        let Ok(mut map) = self.registry.inner.lock() else {
            return;
        };
        let Some(record) = map.jobs.get_mut(&self.job_id) else {
            return;
        };
        if record.status == JobStatus::Cancelled {
            return;
        }
        record.status = JobStatus::Failed;
        record.stage = "failed".to_string();
        record.error = Some(error);
    }

    pub fn mark_cancelled(&self) {
        let Ok(mut map) = self.registry.inner.lock() else {
            return;
        };
        let Some(record) = map.jobs.get_mut(&self.job_id) else {
            return;
        };
        record.status = JobStatus::Cancelled;
        record.stage = "cancelled".to_string();
        record.error = None;
    }
}

pub fn spawn_job(
    state: AppState,
    kind: JobKind,
    input_path: PathBuf,
    output_path: PathBuf,
    background: Option<[u8; 3]>,
) -> (Uuid, JobSnapshot) {
    let output_path_text = output_path.to_string_lossy().to_string();
    let (control, snapshot) = state.jobs.create(kind, Some(output_path_text));
    let job_id = control.job_id();

    tokio::spawn(async move {
        let _guard = state.job_lock.clone().lock_owned().await;
        if control.is_cancelled() {
            control.mark_cancelled();
            return;
        }

        if !input_path.is_file() {
            control.mark_failed(format!(
                "Input file was not found: {}",
                input_path.display()
            ));
            return;
        }

        let model_path = state.model_path(BackgroundModel::Ben3);
        if !model_path.is_file() {
            control.mark_failed(
                "BEN3 FP16 model is not downloaded. Download it before processing.".to_string(),
            );
            return;
        }

        control.set_running("loading_model", Some(0.01));

        let worker_state = state.clone();
        let worker_control = control.clone();
        let worker_output = output_path.clone();
        let result = tokio::task::spawn_blocking(move || match kind {
            JobKind::Image => crate::image::remove_background_image(
                &model_path,
                &worker_state.environment,
                &input_path,
                &worker_output,
                background,
                &worker_control,
            ),
            JobKind::Video => crate::video::remove_background_video(
                &model_path,
                &worker_state.environment,
                &input_path,
                &worker_output,
                background,
                &worker_control,
            ),
        })
        .await
        .map_err(|err| format!("Background removal task failed: {err}"));

        match result {
            Ok(Ok(())) => {
                if control.is_cancelled() {
                    control.mark_cancelled();
                    let _ = std::fs::remove_file(&output_path);
                } else {
                    control.mark_completed();
                }
            }
            Ok(Err(error)) => {
                let cancelled = control.is_cancelled() || error == CANCELLED_MESSAGE;
                let _ = std::fs::remove_file(&output_path);
                if cancelled {
                    control.mark_cancelled();
                } else {
                    control.mark_failed(error);
                }
            }
            Err(error) => {
                let cancelled = control.is_cancelled();
                let _ = std::fs::remove_file(&output_path);
                if cancelled {
                    control.mark_cancelled();
                } else {
                    control.mark_failed(error);
                }
            }
        }

        control.clear_pids();
    });

    (job_id, snapshot)
}

pub fn terminate_pid(pid: u32) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .status();
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/F", "/PID", &pid.to_string()])
            .status();
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
    }
}
