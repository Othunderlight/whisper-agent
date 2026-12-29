use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::compute::ComputeMode;
use crate::models::{LocalModel, TINYASR_VAD_FILENAME};
use serde::Serialize;
use transcribe_cpp::{
    Backend, Device, DeviceType, Model, ModelOptions, RunExtension, RunOptions, SessionOptions,
    Task, TimestampKind, TranscriptStyle, WhisperRunOptions,
};

const COHERE_LANGUAGES: [&str; 14] = [
    "ar", "de", "el", "en", "es", "fr", "it", "ja", "ko", "nl", "pl", "pt", "vi", "zh",
];

#[derive(Debug, Clone)]
pub struct TranscriptionInput {
    pub model: LocalModel,
    pub model_path: PathBuf,
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub language: Option<String>,
    pub initial_prompt: Option<String>,
    pub device_id: Option<String>,
    pub transcript_style: Option<String>,
    pub word_timestamps: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptionWord {
    pub text: String,
    pub start_ms: i64,
    pub end_ms: i64,
}

#[derive(Debug, Clone)]
pub struct TranscriptionOutput {
    pub text: String,
    pub inference_device: String,
    pub words: Vec<TranscriptionWord>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputeDevice {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone)]
struct ResolvedDevice {
    id: String,
    name: String,
    device: Device,
    backend: Backend,
}

#[derive(Clone)]
pub struct TranscriptionEngine {
    mode: ComputeMode,
    transcribe_cache: Arc<Mutex<HashMap<String, Model>>>,
    tinyasr_cache: Arc<Mutex<HashMap<String, Arc<tinyasr::Models>>>>,
    load_lock: Arc<Mutex<()>>,
}

impl TranscriptionEngine {
    pub fn new(mode: ComputeMode) -> Self {
        Self {
            mode,
            transcribe_cache: Arc::new(Mutex::new(HashMap::new())),
            tinyasr_cache: Arc::new(Mutex::new(HashMap::new())),
            load_lock: Arc::new(Mutex::new(())),
        }
    }

    pub async fn transcribe(
        &self,
        input: TranscriptionInput,
    ) -> Result<TranscriptionOutput, String> {
        let engine = self.clone();
        tokio::task::spawn_blocking(move || engine.transcribe_blocking(input))
            .await
            .map_err(|err| format!("transcription task failed: {err}"))?
    }

    pub async fn list_devices(&self) -> Result<Vec<ComputeDevice>, String> {
        let engine = self.clone();
        tokio::task::spawn_blocking(move || engine.list_devices_blocking())
            .await
            .map_err(|err| format!("device listing task failed: {err}"))?
    }

    pub async fn validate_model(
        &self,
        model: LocalModel,
        model_path: PathBuf,
    ) -> Result<bool, String> {
        let engine = self.clone();
        tokio::task::spawn_blocking(move || engine.validate_model_blocking(model, &model_path))
            .await
            .map_err(|err| format!("model validation task failed: {err}"))?
    }

    fn transcribe_blocking(
        &self,
        input: TranscriptionInput,
    ) -> Result<TranscriptionOutput, String> {
        if input.sample_rate == 0 {
            return Err("sampleRate must be greater than 0".to_string());
        }

        if input.samples.is_empty() {
            return Err("samples must not be empty".to_string());
        }

        let filtered_samples: Vec<f32> = input
            .samples
            .iter()
            .copied()
            .filter(|sample| sample.is_finite())
            .collect();

        if filtered_samples.is_empty() {
            return Err("no finite samples provided".to_string());
        }

        let processed = resample_to_16khz(&filtered_samples, input.sample_rate);
        if processed.is_empty() {
            return Err("unable to resample audio".to_string());
        }

        if input.model.is_tiny_asr() {
            return self.transcribe_with_tinyasr(&input, processed);
        }

        let device = self.resolve_device_blocking(input.device_id.as_deref())?;
        let model = self.model_for_path(input.model, &input.model_path, &device)?;
        let mut session = model
            .session_with(&SessionOptions::default())
            .map_err(|err| format!("failed to create transcription state: {err}"))?;
        let options = build_run_options(&input)?;
        let transcript = session
            .run(&processed, &options)
            .map_err(|err| format!("failed to run inference: {err}"))?;
        let words = if input.word_timestamps {
            map_transcript_words(&transcript)
        } else {
            Vec::new()
        };

        Ok(TranscriptionOutput {
            text: transcript.text.trim().to_string(),
            inference_device: device.name.clone(),
            words,
        })
    }

    fn transcribe_with_tinyasr(
        &self,
        input: &TranscriptionInput,
        processed: Vec<f32>,
    ) -> Result<TranscriptionOutput, String> {
        let models = self.tinyasr_for_model(&input.model_path)?;
        let requested_language = input
            .language
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("auto"));
        let language = resolve_tinyasr_language(&models.langs(), requested_language)?;

        let mut transcription =
            tinyasr::Transcription::new(&models, &language, tinyasr::DEFAULT_BEAM)?;
        transcription.push(&processed);
        transcription.finish();

        let mut transcript = String::new();
        for words in &mut transcription {
            for word in words {
                let text = word.text.trim();
                if text.is_empty() {
                    continue;
                }
                if !transcript.is_empty() && !word.join {
                    transcript.push(' ');
                }
                transcript.push_str(text);
            }
        }

        Ok(TranscriptionOutput {
            text: transcript.trim().to_string(),
            inference_device: "CPU".to_string(),
            words: Vec::new(),
        })
    }

    fn tinyasr_for_model(&self, model_path: &Path) -> Result<Arc<tinyasr::Models>, String> {
        let model_key = model_path
            .to_str()
            .ok_or_else(|| "model path is not valid UTF-8".to_string())?
            .to_string();

        if let Some(existing) = self
            .tinyasr_cache
            .lock()
            .map_err(|_| "tinyasr cache lock poisoned".to_string())?
            .get(&model_key)
            .cloned()
        {
            return Ok(existing);
        }

        let _load_guard = self
            .load_lock
            .lock()
            .map_err(|_| "model load lock poisoned".to_string())?;

        if let Some(existing) = self
            .tinyasr_cache
            .lock()
            .map_err(|_| "tinyasr cache lock poisoned".to_string())?
            .get(&model_key)
            .cloned()
        {
            return Ok(existing);
        }

        let vad_path = model_path
            .parent()
            .ok_or_else(|| "tinyasr model path has no parent directory".to_string())?
            .join(TINYASR_VAD_FILENAME);

        let mut models = tinyasr::Models::load_file(model_path, &vad_path)
            .map_err(|err| format!("failed to load tinyasr model: {err}"))?;
        let threads = std::thread::available_parallelism()
            .map(|value| value.get())
            .unwrap_or(1);
        models.set_threads(threads);

        let models = Arc::new(models);
        let mut cache = self
            .tinyasr_cache
            .lock()
            .map_err(|_| "tinyasr cache lock poisoned".to_string())?;

        Ok(cache.entry(model_key).or_insert_with(|| models).clone())
    }

    fn validate_model_blocking(
        &self,
        model: LocalModel,
        model_path: &Path,
    ) -> Result<bool, String> {
        if !model_path.exists() {
            return Ok(false);
        }

        if model.is_tiny_asr() {
            return self.tinyasr_for_model(model_path).map(|_| true);
        }

        Model::load_with(
            model_path,
            &ModelOptions {
                metadata_only: true,
                ..Default::default()
            },
        )
        .map(|_| true)
        .map_err(|err| format!("failed to validate transcription model: {err}"))
    }

    fn model_for_path(
        &self,
        model: LocalModel,
        model_path: &Path,
        device: &ResolvedDevice,
    ) -> Result<Model, String> {
        let model_key = model_path
            .to_str()
            .ok_or_else(|| "model path is not valid UTF-8".to_string())?
            .to_string();
        let key = format!("{model_key}#{}#{}", model.as_slug(), device.id);

        if let Some(existing) = self
            .transcribe_cache
            .lock()
            .map_err(|_| "transcription model cache lock poisoned".to_string())?
            .get(&key)
            .cloned()
        {
            return Ok(existing);
        }

        let _load_guard = self
            .load_lock
            .lock()
            .map_err(|_| "model load lock poisoned".to_string())?;

        if let Some(existing) = self
            .transcribe_cache
            .lock()
            .map_err(|_| "transcription model cache lock poisoned".to_string())?
            .get(&key)
            .cloned()
        {
            return Ok(existing);
        }

        let options = ModelOptions {
            backend: device.backend,
            device: Some(device.device.clone()),
            ..Default::default()
        };
        let loaded = Model::load_with(model_path, &options)
            .map_err(|err| format!("failed to initialize transcription context: {err}"))?;
        let mut cache = self
            .transcribe_cache
            .lock()
            .map_err(|_| "transcription model cache lock poisoned".to_string())?;

        Ok(cache.entry(key).or_insert(loaded).clone())
    }

    fn list_devices_blocking(&self) -> Result<Vec<ComputeDevice>, String> {
        match self.mode {
            ComputeMode::Cpu => Ok(vec![ComputeDevice {
                id: "cpu:0".to_string(),
                name: "CPU".to_string(),
            }]),
            ComputeMode::Gpu => {
                #[cfg(feature = "gpu")]
                {
                    list_gpu_devices()
                }

                #[cfg(not(feature = "gpu"))]
                {
                    Err("gpu mode requested but binary was built without gpu feature".to_string())
                }
            }
        }
    }

    fn resolve_device_blocking(
        &self,
        requested_device_id: Option<&str>,
    ) -> Result<ResolvedDevice, String> {
        let requested_device_id = requested_device_id
            .map(str::trim)
            .filter(|value| !value.is_empty());

        match self.mode {
            ComputeMode::Cpu => {
                if let Some(device_id) = requested_device_id {
                    if device_id != "cpu:0" {
                        return Err(format!("unsupported deviceId '{device_id}'"));
                    }
                }

                let device = transcribe_cpp::devices()
                    .into_iter()
                    .find(|device| device.device_type == DeviceType::Cpu)
                    .ok_or_else(|| "no CPU device available".to_string())?;

                Ok(ResolvedDevice {
                    id: "cpu:0".to_string(),
                    name: "CPU".to_string(),
                    device,
                    backend: Backend::Cpu,
                })
            }
            ComputeMode::Gpu => {
                #[cfg(feature = "gpu")]
                {
                    let devices = list_gpu_device_entries();
                    if devices.is_empty() {
                        return Err(format!("no {} devices available", self.mode.as_str()));
                    }

                    let (compute_device, device) = if let Some(device_id) = requested_device_id {
                        devices
                            .into_iter()
                            .find(|(compute, _)| compute.id == device_id)
                            .ok_or_else(|| format!("unsupported deviceId '{device_id}'"))?
                    } else {
                        devices
                            .into_iter()
                            .next()
                            .expect("checked non-empty devices")
                    };
                    let backend = backend_for_device(&device);

                    Ok(ResolvedDevice {
                        id: compute_device.id,
                        name: compute_device.name,
                        device,
                        backend,
                    })
                }

                #[cfg(not(feature = "gpu"))]
                {
                    let _ = requested_device_id;
                    Err("gpu mode requested but binary was built without gpu feature".to_string())
                }
            }
        }
    }
}

fn build_run_options(input: &TranscriptionInput) -> Result<RunOptions, String> {
    let language = requested_language(input.language.as_deref());
    let transcript_style = resolve_transcript_style(input.transcript_style.as_deref())?;
    let is_cohere = matches!(input.model, LocalModel::Cohere(_));

    if !is_cohere && (transcript_style.is_some() || input.word_timestamps) {
        return Err(
            "transcript style and word timestamps are only supported for Cohere Transcribe models"
                .to_string(),
        );
    }

    let mut options = RunOptions {
        task: Task::Transcribe,
        timestamps: TimestampKind::None,
        transcript_style: TranscriptStyle::Default,
        language: language.clone(),
        ..Default::default()
    };

    match input.model {
        LocalModel::Cohere(_) => {
            options.transcript_style = transcript_style.unwrap_or(TranscriptStyle::Clean);
            options.language = resolve_cohere_language(language.as_deref())?;
            options.timestamps = if input.word_timestamps {
                TimestampKind::Word
            } else {
                TimestampKind::None
            };
        }
        LocalModel::Whisper(_) => {
            if let Some(prompt) = sanitize_prompt(input.initial_prompt.as_deref()) {
                options.family = Some(RunExtension::Whisper(WhisperRunOptions {
                    initial_prompt: Some(prompt),
                    ..Default::default()
                }));
            }
        }
        LocalModel::TinyAsr(_) => {
            return Err("tinyasr does not use transcribe runtime".to_string());
        }
    }

    Ok(options)
}

fn resolve_transcript_style(value: Option<&str>) -> Result<Option<TranscriptStyle>, String> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };

    match value.to_ascii_lowercase().as_str() {
        "clean" => Ok(Some(TranscriptStyle::Clean)),
        "verbatim" | "verbose" => Ok(Some(TranscriptStyle::Verbatim)),
        other => Err(format!(
            "unsupported transcript style '{other}'; supported styles: clean, verbatim"
        )),
    }
}

fn map_transcript_words(transcript: &transcribe_cpp::Transcript) -> Vec<TranscriptionWord> {
    transcript
        .words
        .iter()
        .filter_map(|word| {
            let text = word.text.trim();
            if text.is_empty() {
                return None;
            }

            let start_ms = word.t0_ms.max(0);
            Some(TranscriptionWord {
                text: text.to_string(),
                start_ms,
                end_ms: word.t1_ms.max(start_ms),
            })
        })
        .collect()
}

fn requested_language(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("auto"))
        .map(str::to_string)
}

fn resolve_cohere_language(requested: Option<&str>) -> Result<Option<String>, String> {
    let Some(requested) = requested else {
        return Ok(None);
    };

    let normalized = requested.to_ascii_lowercase().replace('_', "-");
    let base = normalized.split('-').next().unwrap_or_default();
    if base.is_empty() || base == "auto" {
        return Ok(None);
    }

    if COHERE_LANGUAGES.contains(&base) {
        return Ok(Some(base.to_string()));
    }

    Err(format!(
        "unsupported language '{requested}' for Cohere Transcribe 2.0; supported languages: {}",
        COHERE_LANGUAGES.join(", ")
    ))
}

fn sanitize_prompt(value: Option<&str>) -> Option<String> {
    let prompt: String = value?.trim().chars().filter(|ch| *ch != '\0').collect();
    (!prompt.is_empty()).then_some(prompt)
}

fn resolve_tinyasr_language(
    languages: &[&str],
    requested: Option<&str>,
) -> Result<String, String> {
    let first = languages
        .first()
        .ok_or_else(|| "tinyasr model has no languages".to_string())?;

    let Some(requested) = requested else {
        return Ok((*first).to_string());
    };

    let requested = requested.to_ascii_lowercase().replace('_', "-");
    let base = requested.split('-').next().unwrap_or(&requested);

    if let Some(exact) = languages
        .iter()
        .find(|code| code.to_ascii_lowercase().replace('_', "-") == requested)
    {
        return Ok((*exact).to_string());
    }

    let matching = languages.iter().find(|code| {
        code.to_ascii_lowercase()
            .replace('_', "-")
            .split('-')
            .next()
            .is_some_and(|code_base| code_base == base)
    });

    Ok(matching.unwrap_or(first).to_string())
}

fn resample_to_16khz(samples: &[f32], sample_rate: u32) -> Vec<f32> {
    const TARGET_RATE: u32 = 16_000;

    if sample_rate == 0 || samples.is_empty() {
        return Vec::new();
    }

    if sample_rate == TARGET_RATE {
        return samples.to_vec();
    }

    let ratio = f64::from(TARGET_RATE) / f64::from(sample_rate);
    let output_len = ((samples.len() as f64) * ratio).ceil().max(1.0) as usize;
    let mut output = Vec::with_capacity(output_len);

    for index in 0..output_len {
        let source_pos = (index as f64) / ratio;
        let lower = source_pos.floor() as usize;
        let fraction = source_pos - (lower as f64);

        let value = if lower + 1 < samples.len() {
            let first = samples[lower];
            let second = samples[lower + 1];
            first + ((second - first) * fraction as f32)
        } else {
            samples[lower]
        };

        output.push(value);
    }

    output
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::models::{CohereModel, CohereModelSize, CohereQuantization, LocalModel};

    use super::{
        build_run_options, requested_language, resolve_cohere_language, resolve_tinyasr_language,
        TranscriptionInput,
    };

    fn test_input(model: LocalModel) -> TranscriptionInput {
        TranscriptionInput {
            model,
            model_path: PathBuf::from("model"),
            samples: Vec::new(),
            sample_rate: 16_000,
            language: Some("en".to_string()),
            initial_prompt: Some("Glossary".to_string()),
            device_id: None,
            transcript_style: None,
            word_timestamps: false,
        }
    }

    #[test]
    fn cohere_run_options_use_clean_style_and_ignore_prompt() {
        let input = test_input(LocalModel::Cohere(CohereModel::new(
            CohereModelSize::Nano,
            CohereQuantization::Q4KM,
        )));
        let options = build_run_options(&input).expect("options should build");
        assert_eq!(
            options.transcript_style,
            transcribe_cpp::TranscriptStyle::Clean
        );
        assert_eq!(options.language.as_deref(), Some("en"));
        assert!(options.family.is_none());
        assert_eq!(
            options.timestamps,
            transcribe_cpp::TimestampKind::None
        );
    }

    #[test]
    fn cohere_run_options_support_verbatim_and_word_timestamps() {
        let mut input = test_input(LocalModel::Cohere(CohereModel::new(
            CohereModelSize::Nano,
            CohereQuantization::Q4KM,
        )));
        input.transcript_style = Some("verbatim".to_string());
        input.word_timestamps = true;
        let options = build_run_options(&input).expect("options should build");
        assert_eq!(
            options.transcript_style,
            transcribe_cpp::TranscriptStyle::Verbatim
        );
        assert_eq!(options.timestamps, transcribe_cpp::TimestampKind::Word);
    }

    #[test]
    fn non_cohere_rejects_style_and_timestamps() {
        let mut input = test_input(LocalModel::Whisper(crate::models::WhisperModel::Tiny));
        input.transcript_style = Some("clean".to_string());
        assert!(build_run_options(&input).is_err());

        input.transcript_style = None;
        input.word_timestamps = true;
        assert!(build_run_options(&input).is_err());
    }

    #[test]
    fn whisper_run_options_keep_prompt() {
        let input = test_input(LocalModel::Whisper(crate::models::WhisperModel::Tiny));
        let options = build_run_options(&input).expect("options should build");
        assert_eq!(
            options.transcript_style,
            transcribe_cpp::TranscriptStyle::Default
        );
        let Some(transcribe_cpp::RunExtension::Whisper(whisper)) = options.family else {
            panic!("expected whisper prompt extension");
        };
        assert_eq!(whisper.initial_prompt.as_deref(), Some("Glossary"));
    }

    #[test]
    fn cohere_language_resolution() {
        assert_eq!(
            resolve_cohere_language(Some("en")),
            Ok(Some("en".to_string()))
        );
        assert_eq!(
            resolve_cohere_language(Some("pt-BR")),
            Ok(Some("pt".to_string()))
        );
        assert_eq!(
            resolve_cohere_language(Some("zh_CN")),
            Ok(Some("zh".to_string()))
        );
        assert_eq!(resolve_cohere_language(Some("auto")), Ok(None));
        assert_eq!(resolve_cohere_language(None), Ok(None));
        assert!(resolve_cohere_language(Some("ru")).is_err());
    }

    #[test]
    fn requested_language_ignores_auto() {
        assert_eq!(requested_language(Some("auto")), None);
        assert_eq!(requested_language(Some(" en ")), Some("en".to_string()));
        assert_eq!(requested_language(Some("")), None);
        assert_eq!(requested_language(None), None);
    }

    #[test]
    fn tinyasr_language_resolution() {
        let arabic = [
            "ar",
            "ar-EG",
            "ar-Levantine",
            "ar-Gulf",
            "ar-IQ",
            "ar-MA",
        ];
        let multilingual = ["en", "ru", "uk"];

        assert_eq!(resolve_tinyasr_language(&arabic, Some("ar")), Ok("ar".to_string()));
        assert_eq!(resolve_tinyasr_language(&arabic, Some("AR-eg")), Ok("ar-EG".to_string()));
        assert_eq!(
            resolve_tinyasr_language(&arabic, Some("ar_SA")),
            Ok("ar".to_string())
        );
        assert_eq!(resolve_tinyasr_language(&arabic, Some("en")), Ok("ar".to_string()));
        assert_eq!(resolve_tinyasr_language(&arabic, None), Ok("ar".to_string()));
        assert_eq!(resolve_tinyasr_language(&multilingual, Some("uk")), Ok("uk".to_string()));
        assert_eq!(resolve_tinyasr_language(&multilingual, Some("fr")), Ok("en".to_string()));
        assert!(resolve_tinyasr_language(&[], Some("en")).is_err());
    }
}

pub fn ensure_gpu_runtime_available() -> Result<(), String> {
    #[cfg(feature = "gpu")]
    {
        if list_gpu_devices()?.is_empty() {
            return Err("no GPU-capable backend detected".to_string());
        }

        return Ok(());
    }

    #[cfg(not(feature = "gpu"))]
    {
        Err("gpu runtime check requested but gpu feature is not enabled".to_string())
    }
}

#[cfg(feature = "gpu")]
fn list_gpu_devices() -> Result<Vec<ComputeDevice>, String> {
    Ok(list_gpu_device_entries()
        .into_iter()
        .map(|(device, _)| device)
        .collect())
}

#[cfg(feature = "gpu")]
fn list_gpu_device_entries() -> Vec<(ComputeDevice, Device)> {
    let mut entries = Vec::new();
    let mut gpu_index = 0usize;

    for device in transcribe_cpp::devices() {
        if !matches!(device.device_type, DeviceType::Gpu | DeviceType::Igpu) {
            continue;
        }

        entries.push((
            ComputeDevice {
                id: format!("gpu:{gpu_index}"),
                name: describe_device(&device),
            },
            device,
        ));
        gpu_index += 1;
    }

    entries
}

#[cfg(feature = "gpu")]
fn backend_for_device(device: &Device) -> Backend {
    match device.kind.trim().to_ascii_lowercase().as_str() {
        "metal" => Backend::Metal,
        "vulkan" => Backend::Vulkan,
        "cuda" => Backend::Cuda,
        "rocm" => Backend::Rocm,
        _ => Backend::Auto,
    }
}

#[cfg(feature = "gpu")]
fn describe_device(device: &Device) -> String {
    let description = device.description.trim();
    let name = device.name.trim();
    let label = if !description.is_empty() {
        description
    } else if !name.is_empty() {
        name
    } else {
        "GPU"
    };

    let kind = device.kind.trim();
    let backend = match kind.to_ascii_lowercase().as_str() {
        "metal" => "Metal",
        "vulkan" => "Vulkan",
        "cuda" => "CUDA",
        "rocm" => "ROCm",
        _ => kind,
    };

    if backend.is_empty() || backend.eq_ignore_ascii_case(label) {
        label.to_string()
    } else {
        format!("{label} ({backend})")
    }
}
