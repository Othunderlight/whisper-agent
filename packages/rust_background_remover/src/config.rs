use std::net::IpAddr;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct SidecarConfig {
    pub host: IpAddr,
    pub port: u16,
    pub models_dir: PathBuf,
}

impl SidecarConfig {
    pub fn from_env() -> Result<Self, String> {
        let host = std::env::var("RUST_BACKGROUND_REMOVER_HOST")
            .ok()
            .and_then(|value| value.parse::<IpAddr>().ok())
            .unwrap_or_else(|| "127.0.0.1".parse().expect("static host is valid"));

        let port = std::env::var("RUST_BACKGROUND_REMOVER_PORT")
            .ok()
            .and_then(|value| value.parse::<u16>().ok())
            .unwrap_or(7773);

        let models_dir = std::env::var("RUST_BACKGROUND_REMOVER_MODELS_DIR")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::current_dir()
                    .unwrap_or_else(|_| PathBuf::from("."))
                    .join("models")
            });

        Ok(Self {
            host,
            port,
            models_dir,
        })
    }

    pub fn bind_address(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}
