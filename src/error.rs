use thiserror::Error;

#[derive(Debug, Error)]
pub enum SynthError {
    #[error("no output device found")]
    NoOutputDevice,

    #[error("failed to query output device configs: {0}")]
    DeviceConfigs(#[from] cpal::SupportedStreamConfigsError),

    #[error("no supported output config")]
    NoSupportedConfig,

    #[error("failed to build output stream: {0}")]
    StreamBuild(#[from] cpal::BuildStreamError),

    #[error("failed to play stream: {0}")]
    StreamPlay(#[from] cpal::PlayStreamError),
}
