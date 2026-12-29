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
pub enum CohereModelSize {
    Nano,
    Full,
}

impl CohereModelSize {
    const ALL: [Self; 2] = [Self::Nano, Self::Full];

    fn repo(self) -> &'static str {
        match self {
            Self::Nano => "handy-computer/cohere-transcribe-2.0-nano-gguf",
            Self::Full => "handy-computer/cohere-transcribe-2.0-gguf",
        }
    }

    fn filename_prefix(self) -> &'static str {
        match self {
            Self::Nano => "cohere-transcribe-2.0-nano",
            Self::Full => "cohere-transcribe-2.0",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CohereQuantization {
    Q4KM,
    Q5KM,
    Q6K,
    Q8Zero,
    Bf16,
}

impl CohereQuantization {
    const ALL: [Self; 5] = [Self::Q4KM, Self::Q5KM, Self::Q6K, Self::Q8Zero, Self::Bf16];

    fn file_token(self) -> &'static str {
        match self {
            Self::Q4KM => "Q4_K_M",
            Self::Q5KM => "Q5_K_M",
            Self::Q6K => "Q6_K",
            Self::Q8Zero => "Q8_0",
            Self::Bf16 => "BF16",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CohereModel {
    pub size: CohereModelSize,
    pub quantization: CohereQuantization,
}

impl CohereModel {
    pub const fn new(size: CohereModelSize, quantization: CohereQuantization) -> Self {
        Self { size, quantization }
    }

    pub fn all() -> impl Iterator<Item = Self> {
        CohereModelSize::ALL.into_iter().flat_map(|size| {
            CohereQuantization::ALL
                .into_iter()
                .map(move |quantization| Self { size, quantization })
        })
    }

    pub fn from_slug(value: &str) -> Option<Self> {
        let normalized = value.trim().to_ascii_lowercase().replace('_', "-");
        let rest = normalized.strip_prefix("cohere-")?;
        let rest = rest.strip_prefix("transcribe-").unwrap_or(rest);

        let (size, quant) = if let Some(rest) = rest
            .strip_prefix("2.0-nano-")
            .or_else(|| rest.strip_prefix("2-0-nano-"))
        {
            (CohereModelSize::Nano, rest)
        } else if let Some(rest) = rest.strip_prefix("nano-") {
            (CohereModelSize::Nano, rest)
        } else if let Some(rest) = rest
            .strip_prefix("2.0-")
            .or_else(|| rest.strip_prefix("2-0-"))
            .or_else(|| rest.strip_prefix("2b-"))
        {
            (CohereModelSize::Full, rest)
        } else {
            return None;
        };

        let quantization = match quant {
            "q4-k-m" => CohereQuantization::Q4KM,
            "q5-k-m" => CohereQuantization::Q5KM,
            "q6-k" => CohereQuantization::Q6K,
            "q8-0" => CohereQuantization::Q8Zero,
            "bf16" => CohereQuantization::Bf16,
            _ => return None,
        };

        Some(Self { size, quantization })
    }

    pub fn as_slug(self) -> &'static str {
        match (self.size, self.quantization) {
            (CohereModelSize::Nano, CohereQuantization::Q4KM) => "cohere-nano-q4-k-m",
            (CohereModelSize::Nano, CohereQuantization::Q5KM) => "cohere-nano-q5-k-m",
            (CohereModelSize::Nano, CohereQuantization::Q6K) => "cohere-nano-q6-k",
            (CohereModelSize::Nano, CohereQuantization::Q8Zero) => "cohere-nano-q8-0",
            (CohereModelSize::Nano, CohereQuantization::Bf16) => "cohere-nano-bf16",
            (CohereModelSize::Full, CohereQuantization::Q4KM) => "cohere-2b-q4-k-m",
            (CohereModelSize::Full, CohereQuantization::Q5KM) => "cohere-2b-q5-k-m",
            (CohereModelSize::Full, CohereQuantization::Q6K) => "cohere-2b-q6-k",
            (CohereModelSize::Full, CohereQuantization::Q8Zero) => "cohere-2b-q8-0",
            (CohereModelSize::Full, CohereQuantization::Bf16) => "cohere-2b-bf16",
        }
    }

    pub fn filename(self) -> String {
        format!(
            "{}-{}.gguf",
            self.size.filename_prefix(),
            self.quantization.file_token()
        )
    }

    pub fn download_url(self) -> String {
        if let Some(override_url) = env_url_override(self.as_slug()) {
            return override_url;
        }

        format!(
            "https://huggingface.co/{}/resolve/main/{}",
            self.size.repo(),
            self.filename()
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LocalModel {
    Whisper(WhisperModel),
    TinyAsr(TinyAsrModel),
    Cohere(CohereModel),
}

impl LocalModel {
    pub fn from_slug(value: &str) -> Option<Self> {
        if let Some(whisper) = WhisperModel::from_slug(value) {
            return Some(Self::Whisper(whisper));
        }
        if let Some(tinyasr) = TinyAsrModel::from_slug(value) {
            return Some(Self::TinyAsr(tinyasr));
        }
        CohereModel::from_slug(value).map(Self::Cohere)
    }

    pub fn as_slug(self) -> String {
        match self {
            Self::Whisper(model) => model.as_slug().to_string(),
            Self::TinyAsr(model) => model.as_slug(),
            Self::Cohere(model) => model.as_slug().to_string(),
        }
    }

    pub fn is_tiny_asr(self) -> bool {
        matches!(self, Self::TinyAsr(_))
    }

    pub fn subdir(self) -> Option<String> {
        match self {
            Self::Whisper(_) | Self::Cohere(_) => None,
            Self::TinyAsr(model) => Some(model.as_slug()),
        }
    }

    pub fn primary_filename(self) -> String {
        match self {
            Self::Whisper(model) => model.filename().to_string(),
            Self::TinyAsr(model) => model.asr_filename(),
            Self::Cohere(model) => model.filename(),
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
            Self::Cohere(model) => vec![ModelFile {
                filename: model.filename(),
                url: model.download_url(),
                gzip: false,
            }],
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
        for model in CohereModel::all() {
            models.push(model.as_slug());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cohere_models_round_trip_slugs_and_files() {
        for model in CohereModel::all() {
            let slug = model.as_slug();
            assert_eq!(LocalModel::from_slug(slug), Some(LocalModel::Cohere(model)));
            assert!(LocalModel::supported().contains(&slug));
            assert!(model.filename().ends_with(".gguf"));
            assert!(model.download_url().ends_with(&model.filename()));
        }
    }

    #[test]
    fn cohere_models_accept_aliases() {
        assert_eq!(
            CohereModel::from_slug("cohere-transcribe-2.0-nano-q4_k_m"),
            Some(CohereModel::new(
                CohereModelSize::Nano,
                CohereQuantization::Q4KM
            ))
        );
        assert_eq!(
            CohereModel::from_slug("cohere-2.0-bf16"),
            Some(CohereModel::new(
                CohereModelSize::Full,
                CohereQuantization::Bf16
            ))
        );
        assert_eq!(CohereModel::from_slug("cohere-nano-f16"), None);
    }

    #[test]
    fn cohere_model_filenames_match_releases() {
        let nano = CohereModel::new(CohereModelSize::Nano, CohereQuantization::Q8Zero);
        assert_eq!(nano.filename(), "cohere-transcribe-2.0-nano-Q8_0.gguf");
        assert_eq!(
            nano.download_url(),
            "https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf/resolve/main/cohere-transcribe-2.0-nano-Q8_0.gguf"
        );

        let full = CohereModel::new(CohereModelSize::Full, CohereQuantization::Bf16);
        assert_eq!(full.filename(), "cohere-transcribe-2.0-BF16.gguf");
        assert_eq!(
            full.download_url(),
            "https://huggingface.co/handy-computer/cohere-transcribe-2.0-gguf/resolve/main/cohere-transcribe-2.0-BF16.gguf"
        );
    }
}
