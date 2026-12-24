use std::path::PathBuf;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::downloads::{
    existing_valid_model_size, remove_model_files, DownloadJobSnapshot, DownloadStatus,
};
use crate::errors::ApiError;
use crate::jobs::{spawn_job, JobKind, JobSnapshot};
use crate::models::BackgroundModel;
use crate::state::AppState;

pub fn create_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(get_health))
        .route("/v1/models/:model/status", get(get_model_status))
        .route("/v1/models/:model/download", post(start_download))
        .route(
            "/v1/models/:model/download/:job_id",
            get(get_download_progress),
        )
        .route(
            "/v1/models/:model/download/:job_id/cancel",
            post(cancel_download),
        )
        .route("/v1/models/:model", delete(delete_model))
        .route("/v1/jobs", post(create_job))
        .route("/v1/jobs/:job_id", get(get_job))
        .route("/v1/jobs/:job_id/cancel", post(cancel_job))
        .with_state(state)
}

#[derive(Debug, Serialize)]
struct HealthResponse {
    status: &'static str,
    mode: &'static str,
}

async fn get_health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        mode: "gpu",
    })
}

#[derive(Debug, Deserialize)]
struct ModelPath {
    model: String,
}

fn parse_model(slug: &str) -> Result<BackgroundModel, ApiError> {
    BackgroundModel::from_slug(slug).ok_or_else(|| {
        ApiError::bad_request(
            "unsupported_model",
            format!("Unsupported background removal model '{slug}'"),
        )
    })
}

fn parse_job_id(value: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(value.trim())
        .map_err(|_| ApiError::bad_request("invalid_job_id", "jobId must be a valid UUID"))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelStatusResponse {
    model: BackgroundModel,
    downloaded: bool,
    valid: bool,
    file_bytes: Option<u64>,
    validation_error: Option<String>,
}

async fn read_model_status(state: &AppState, model: BackgroundModel) -> ModelStatusResponse {
    let path = state.model_path(model);
    let file_bytes = tokio::fs::metadata(&path)
        .await
        .ok()
        .filter(|metadata| metadata.is_file())
        .map(|metadata| metadata.len());
    let downloaded = file_bytes.is_some();
    let valid = file_bytes
        .map(BackgroundModel::is_valid_model_file_len)
        .unwrap_or(false);
    let validation_error = match file_bytes {
        Some(len) if !valid => Some(format!("model file is invalid or incomplete ({len} bytes)")),
        _ => None,
    };

    ModelStatusResponse {
        model,
        downloaded,
        valid,
        file_bytes,
        validation_error,
    }
}

async fn get_model_status(
    State(state): State<AppState>,
    Path(path): Path<ModelPath>,
) -> Result<Json<ModelStatusResponse>, ApiError> {
    let model = parse_model(&path.model)?;
    Ok(Json(read_model_status(&state, model).await))
}

#[derive(Debug, Deserialize)]
struct DownloadJobPath {
    model: String,
    job_id: String,
}

async fn start_download(
    State(state): State<AppState>,
    Path(path): Path<ModelPath>,
) -> Result<Json<DownloadJobSnapshot>, ApiError> {
    let model = parse_model(&path.model)?;
    let destination = state.model_path(model);
    let url = model.download_url();
    let snapshot = state
        .downloads
        .start_or_get_active(model, url, destination, state.http_client.clone())
        .await
        .map_err(|err| ApiError::internal("download_start_failed", err))?;
    Ok(Json(snapshot))
}

async fn get_download_progress(
    State(state): State<AppState>,
    Path(path): Path<DownloadJobPath>,
) -> Result<Json<DownloadJobSnapshot>, ApiError> {
    let model = parse_model(&path.model)?;
    let job_id = parse_job_id(&path.job_id)?;
    let snapshot = state
        .downloads
        .get_job(model, job_id)
        .await
        .ok_or_else(|| ApiError::not_found("download_not_found", "Download job was not found"))?;
    Ok(Json(snapshot))
}

async fn cancel_download(
    State(state): State<AppState>,
    Path(path): Path<DownloadJobPath>,
) -> Result<Json<DownloadJobSnapshot>, ApiError> {
    let model = parse_model(&path.model)?;
    let job_id = parse_job_id(&path.job_id)?;
    let snapshot =
        state.downloads.cancel(model, job_id).await.ok_or_else(|| {
            ApiError::not_found("download_not_found", "Download job was not found")
        })?;
    Ok(Json(snapshot))
}

async fn delete_model(
    State(state): State<AppState>,
    Path(path): Path<ModelPath>,
) -> Result<Json<ModelStatusResponse>, ApiError> {
    let model = parse_model(&path.model)?;

    if let Some(active) = state.downloads.get_active_job(model).await {
        if matches!(
            active.status,
            DownloadStatus::Pending | DownloadStatus::Running
        ) {
            return Err(ApiError::bad_request(
                "download_in_progress",
                "Wait for the active model download to finish or cancel it before deleting",
            ));
        }
    }

    let model_path = state.model_path(model);
    remove_model_files(&model_path).await;
    Ok(Json(read_model_status(&state, model).await))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateJobRequest {
    kind: JobKind,
    input_path: String,
    output_path: String,
    background_color: Option<String>,
}

fn parse_background_color(value: Option<&str>) -> Result<Option<[u8; 3]>, ApiError> {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if raw.eq_ignore_ascii_case("transparent") || raw.eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    let hex = raw.strip_prefix('#').unwrap_or(raw);
    if hex.len() != 6 || !hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(ApiError::bad_request(
            "invalid_background_color",
            "backgroundColor must be a 6-digit hex color such as #00B140",
        ));
    }
    let r = u8::from_str_radix(&hex[0..2], 16)
        .map_err(|_| ApiError::bad_request("invalid_background_color", "Invalid red channel"))?;
    let g = u8::from_str_radix(&hex[2..4], 16)
        .map_err(|_| ApiError::bad_request("invalid_background_color", "Invalid green channel"))?;
    let b = u8::from_str_radix(&hex[4..6], 16)
        .map_err(|_| ApiError::bad_request("invalid_background_color", "Invalid blue channel"))?;
    Ok(Some([r, g, b]))
}

async fn create_job(
    State(state): State<AppState>,
    Json(request): Json<CreateJobRequest>,
) -> Result<(StatusCode, Json<JobSnapshot>), ApiError> {
    let input_text = request.input_path.trim();
    if input_text.is_empty() {
        return Err(ApiError::bad_request(
            "invalid_input_path",
            "inputPath is required",
        ));
    }
    let output_text = request.output_path.trim();
    if output_text.is_empty() {
        return Err(ApiError::bad_request(
            "invalid_output_path",
            "outputPath is required",
        ));
    }

    let input_path = PathBuf::from(input_text);
    if !input_path.is_file() {
        return Err(ApiError::bad_request(
            "input_not_found",
            format!("Input file was not found: {input_text}"),
        ));
    }
    let output_path = PathBuf::from(output_text);
    let background = parse_background_color(request.background_color.as_deref())?;

    let model = BackgroundModel::Ben3;
    let model_path = state.model_path(model);
    if existing_valid_model_size(&model_path).await.is_none() {
        return Err(ApiError::bad_request(
            "model_not_downloaded",
            "BEN3 FP16 model is not downloaded. Download it before processing.",
        ));
    }

    let (job_id, snapshot) = spawn_job(state, request.kind, input_path, output_path, background);
    let _ = job_id;
    Ok((StatusCode::ACCEPTED, Json(snapshot)))
}

async fn get_job(
    State(state): State<AppState>,
    Path(job_id): Path<String>,
) -> Result<Json<JobSnapshot>, ApiError> {
    let job_id = parse_job_id(&job_id)?;
    let snapshot = state
        .jobs
        .get(job_id)
        .ok_or_else(|| ApiError::not_found("job_not_found", "Processing job was not found"))?;
    Ok(Json(snapshot))
}

async fn cancel_job(
    State(state): State<AppState>,
    Path(job_id): Path<String>,
) -> Result<Json<JobSnapshot>, ApiError> {
    let job_id = parse_job_id(&job_id)?;
    let snapshot = state
        .jobs
        .cancel(job_id)
        .ok_or_else(|| ApiError::not_found("job_not_found", "Processing job was not found"))?;
    Ok(Json(snapshot))
}
