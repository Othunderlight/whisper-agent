use serde::{Deserialize, Deserializer, Serialize, Serializer};

const TINYASR_MODELS_BASE_URL: &str = "https://raw.githubusercontent.com/dkaraush/tinyasr/main/models";

pub const TINYASR_VAD_FILENAME: &str = "silero_vad.onnx";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WhisperModel {
    Tiny,
    Base,
    Small,
    Medium,
    Large,
    #[serde(
        alias = "large-turbo",
        alias = "large_v3_turbo",
        alias = "large-v3-turbo"
    )]
    Turbo,
    #[serde(
        rename = "hindi2hinglish",
        alias = "hindi-hinglish",
        alias = "hindi2hinglish-apex",
        alias = "whisper-hindi2hinglish-apex"
    )]
    Hindi2Hinglish,
}

impl WhisperModel {
    pub fn from_slug(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "tiny" => Some(Self::Tiny),
            "base" => Some(Self::Base),
            "small" => Some(Self::Small),
            "medium" => Some(Self::Medium),
            "large" => Some(Self::Large),
            "turbo" | "large-turbo" | "large_v3_turbo" | "large-v3-turbo" => Some(Self::Turbo),
            "hindi2hinglish"
            | "hindi-hinglish"
            | "hindi2hinglish-apex"
            | "whisper-hindi2hinglish-apex" => Some(Self::Hindi2Hinglish),
            _ => None,
        }
    }

    pub fn as_slug(self) -> &'static str {
        match self {
            Self::Tiny => "tiny",
            Self::Base => "base",
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
            Self::Turbo => "turbo",
            Self::Hindi2Hinglish => "hindi2hinglish",
        }
    }

    pub fn filename(self) -> &'static str {
        match self {
            Self::Tiny => "ggml-tiny.bin",
            Self::Base => "ggml-base.bin",
            Self::Small => "ggml-small.bin",
            Self::Medium => "ggml-medium.bin",
            Self::Large => "ggml-large-v3.bin",
            Self::Turbo => "ggml-large-v3-turbo.bin",
            Self::Hindi2Hinglish => "ggml-hindi2hinglish-apex-q5_1.bin",
        }
    }

    pub fn download_url(self) -> String {
        if let Some(override_url) = env_url_override(self.as_slug()) {
            return override_url;
        }

        match self {
            Self::Tiny => "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.bin",
            Self::Base => "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin",
            Self::Small => {
                "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin"
            }
            Self::Medium => {
                "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-medium.bin"
            }
            Self::Large => {
                "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3.bin"
            }
            Self::Turbo => {
                "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo.bin"
            }
            Self::Hindi2Hinglish => {
                "https://huggingface.co/ryoiki-tenkai/whisper-hindi2hinglish-apex-ggml/resolve/main/ggml-hindi2hinglish-apex-q5_1.bin"
            }
        }
        .to_string()
    }

    pub fn supported() -> &'static [&'static str] {
        &[
            "tiny",
            "base",
            "small",
            "medium",
            "large",
            "turbo",
            "hindi2hinglish",
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TinyAsrModel {
    EnRuUk,
    EnEsItPt,
    Uz,
    EnFa,
    EnKm,
    Ar,
    IdMs,
    FrDe,
    Zh,
    TrAz,
    HiMrUr,
}

impl TinyAsrModel {
    const ALL: [Self; 11] = [
        Self::EnRuUk,
        Self::EnEsItPt,
        Self::Uz,
        Self::EnFa,
        Self::EnKm,
        Self::Ar,
        Self::IdMs,
        Self::FrDe,
        Self::Zh,
        Self::TrAz,
        Self::HiMrUr,
    ];

    pub fn from_slug(value: &str) -> Option<Self> {
        let normalized = value.trim().to_ascii_lowercase();
        let source = normalized.strip_prefix("tinyasr-")?;
        Self::ALL.into_iter().find(|model| model.source_slug() == source)
    }

    pub fn as_slug(self) -> String {
        format!("tinyasr-{}", self.source_slug())
    }

    pub fn source_slug(self) -> &'static str {
        match self {
            Self::EnRuUk => "en-ru-uk",
            Self::EnEsItPt => "en-es-it-pt",
            Self::Uz => "uz",
            Self::EnFa => "en-fa",
            Self::EnKm => "en-km",
            Self::Ar => "ar",
            Self::IdMs => "id-ms",
            Self::FrDe => "fr-de",
            Self::Zh => "zh",
            Self::TrAz => "tr-az",
            Self::HiMrUr => "hi-mr-ur",
        }
    }

    pub fn asr_filename(self) -> String {
        format!("{}.tzf", self.source_slug())
    }

    pub fn asr_download_url(self) -> String {
        let slug = self.as_slug();
        if let Some(override_url) = env_url_override(&slug) {
            return override_url;
        }

        format!(
            "{TINYASR_MODELS_BASE_URL}/{}.tzf.gz",
            self.source_slug()
        )
    }

    pub fn vad_download_url() -> String {
        format!("{TINYASR_MODELS_BASE_URL}/{TINYASR_VAD_FILENAME}.gz")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LocalModel {
    Whisper(WhisperModel),
    TinyAsr(TinyAsrModel),
}

impl LocalModel {
    pub fn from_slug(value: &str) -> Option<Self> {
        if let Some(whisper) = WhisperModel::from_slug(value) {
            return Some(Self::Whisper(whisper));
        }
        TinyAsrModel::from_slug(value).map(Self::TinyAsr)
    }

    pub fn as_slug(self) -> String {
        match self {
            Self::Whisper(model) => model.as_slug().to_string(),
            Self::TinyAsr(model) => model.as_slug(),
        }
    }

    pub fn is_tiny_asr(self) -> bool {
        matches!(self, Self::TinyAsr(_))
    }

    pub fn subdir(self) -> Option<String> {
        match self {
            Self::Whisper(_) => None,
            Self::TinyAsr(model) => Some(model.as_slug()),
        }
    }

    pub fn primary_filename(self) -> String {
        match self {
            Self::Whisper(model) => model.filename().to_string(),
            Self::TinyAsr(model) => model.asr_filename(),
        }
    }

    pub fn files(self) -> Vec<ModelFile> {
        match self {
            Self::Whisper(model) => vec![ModelFile {
                filename: model.filename().to_string(),
                url: model.download_url(),
                gzip: false,
            }],
            Self::TinyAsr(model) => vec![
                ModelFile {
                    filename: model.asr_filename(),
                    url: model.asr_download_url(),
                    gzip: true,
                },
                ModelFile {
                    filename: TINYASR_VAD_FILENAME.to_string(),
                    url: TinyAsrModel::vad_download_url(),
                    gzip: true,
                },
            ],
        }
    }

    pub fn supported() -> Vec<&'static str> {
        let mut models: Vec<&'static str> = WhisperModel::supported().to_vec();
        for model in TinyAsrModel::ALL {
            models.push(match model {
                TinyAsrModel::EnRuUk => "tinyasr-en-ru-uk",
                TinyAsrModel::EnEsItPt => "tinyasr-en-es-it-pt",
                TinyAsrModel::Uz => "tinyasr-uz",
                TinyAsrModel::EnFa => "tinyasr-en-fa",
                TinyAsrModel::EnKm => "tinyasr-en-km",
                TinyAsrModel::Ar => "tinyasr-ar",
                TinyAsrModel::IdMs => "tinyasr-id-ms",
                TinyAsrModel::FrDe => "tinyasr-fr-de",
                TinyAsrModel::Zh => "tinyasr-zh",
                TinyAsrModel::TrAz => "tinyasr-tr-az",
                TinyAsrModel::HiMrUr => "tinyasr-hi-mr-ur",
            });
        }
        models
    }
}

impl Serialize for LocalModel {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.as_slug())
    }
}

impl<'de> Deserialize<'de> for LocalModel {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let slug = String::deserialize(deserializer)?;
        LocalModel::from_slug(&slug)
            .ok_or_else(|| serde::de::Error::custom(format!("unsupported model '{slug}'")))
    }
}

#[derive(Debug, Clone)]
pub struct ModelFile {
    pub filename: String,
    pub url: String,
    pub gzip: bool,
}

fn env_url_override(slug: &str) -> Option<String> {
    let env_var = format!(
        "RUST_TRANSCRIPTION_MODEL_URL_{}",
        slug.to_ascii_uppercase().replace('-', "_")
    );

    std::env::var(env_var)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}
