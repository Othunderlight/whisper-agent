use serde::{Deserialize, Serialize};

const MODEL_FILENAME: &str = "ben3-fp16.onnx";
const ORIGINAL_MODEL_SHA256: &str =
    "11fe05150ad79bc12ff1b700e0d3e1d01994018723726c4533b4cf158b151005";
const ORIGINAL_MODEL_BYTES: u64 = 216_904_922;
const DEFAULT_MODEL_URL: &str =
    "https://huggingface.co/geek-at/BEN3-ONNX/resolve/main/onnx/model_fp16.onnx";
const MIN_MODEL_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackgroundModel {
    Ben3,
}

impl BackgroundModel {
    pub fn from_slug(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "ben3" | "ben3-fp16" => Some(Self::Ben3),
            _ => None,
        }
    }

    pub fn as_slug(self) -> &'static str {
        match self {
            Self::Ben3 => "ben3",
        }
    }

    pub fn filename(self) -> &'static str {
        match self {
            Self::Ben3 => MODEL_FILENAME,
        }
    }

    pub fn download_url(self) -> String {
        let env_var = format!(
            "RUST_BACKGROUND_REMOVER_MODEL_URL_{}",
            self.as_slug().to_ascii_uppercase()
        );
        if let Ok(value) = std::env::var(env_var) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        DEFAULT_MODEL_URL.to_string()
    }

    pub fn is_default_url(self, url: &str) -> bool {
        let _ = self;
        url.trim() == DEFAULT_MODEL_URL
    }

    pub fn expected_original_sha256(self) -> Option<&'static str> {
        match self {
            Self::Ben3 => Some(ORIGINAL_MODEL_SHA256),
        }
    }

    pub fn expected_original_bytes(self) -> u64 {
        match self {
            Self::Ben3 => ORIGINAL_MODEL_BYTES,
        }
    }

    pub fn is_valid_model_file_len(len: u64) -> bool {
        len >= MIN_MODEL_BYTES
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Ben3 => "BEN3 FP16",
        }
    }
}
