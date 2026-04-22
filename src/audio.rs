use cpal::traits::{DeviceTrait, HostTrait, StreamTrait as _};
use ringbuf::HeapRb;
use ringbuf::traits::Split as _;

use crate::{
    engine::SynthEngine,
    error::SynthError,
    params::{ParamMessage, SharedParams},
};

/// Capacity of the lock-free ring buffer for discrete parameter events.
const PARAM_MSG_CAPACITY: usize = 64;

/// Internal render block size (stack-allocated scratch buffer in the audio callback).
pub const BLOCK_SIZE: usize = 64;

/// Concrete type for the ring-buffer producer (main thread side).
pub type MsgProducer =
    ringbuf::CachingProd<std::sync::Arc<ringbuf::SharedRb<ringbuf::storage::Heap<ParamMessage>>>>;

/// Build a cpal output stream, start playback, and return the stream + producer handle.
///
/// `SynthEngine` and the ring-buffer consumer are moved into the audio closure and
/// are exclusively owned by the audio thread — no `Arc<Mutex<…>>` anywhere.
pub fn build_stream(params: SharedParams) -> Result<(cpal::Stream, MsgProducer, f32), SynthError> {
    let host = cpal::default_host();

    let device = host
        .default_output_device()
        .ok_or(SynthError::NoOutputDevice)?;

    // Find a f32-format config that supports 48 kHz (preferred) or 44.1 kHz.
    // Using with_max_sample_rate() can select 192 kHz, which multiplies CPU work
    // and causes ALSA underruns on typical hardware.
    const PREFERRED_RATES: [u32; 2] = [48_000, 44_100];

    let range = device
        .supported_output_configs()?
        .find(|c| c.sample_format() == cpal::SampleFormat::F32)
        .ok_or(SynthError::NoSupportedConfig)?;

    let preferred = PREFERRED_RATES
        .iter()
        .find(|&&r| {
            let sr = cpal::SampleRate(r);
            sr >= range.min_sample_rate() && sr <= range.max_sample_rate()
        })
        .copied()
        .unwrap_or_else(|| range.max_sample_rate().0);

    let supported_config = range.with_sample_rate(cpal::SampleRate(preferred));

    let sample_rate = supported_config.sample_rate().0 as f32;
    let channels = supported_config.channels() as usize;

    // 48 kHz — enough headroom to avoid underruns without adding audible latency.
    let stream_config = cpal::StreamConfig {
        channels: supported_config.channels(),
        sample_rate: supported_config.sample_rate(),
        buffer_size: cpal::BufferSize::Fixed(512),
    };

    let mut engine = SynthEngine::new(sample_rate);

    // Allocated once here; all further use is allocation-free.
    let rb = HeapRb::<ParamMessage>::new(PARAM_MSG_CAPACITY);
    let (producer, mut consumer) = rb.split();

    let stream = device.build_output_stream(
        &stream_config,
        move |output: &mut [f32], _info: &cpal::OutputCallbackInfo| {
            // `output` is an interleaved f32 buffer: [L, R, L, R, …] for stereo.
            // We render mono blocks and duplicate across channels.
            let frames = output.len() / channels;
            let mut offset = 0_usize;

            while offset < frames {
                let chunk = (frames - offset).min(BLOCK_SIZE);
                // Stack-allocated mono scratch buffer — no heap allocation.
                let mut mono = [0.0_f32; BLOCK_SIZE];
                engine.render(&mut mono[..chunk], &params, &mut consumer);

                for i in 0..chunk {
                    let s = mono[i];
                    for ch in 0..channels {
                        output[(offset + i) * channels + ch] = s;
                    }
                }
                offset += chunk;
            }
        },
        |err| {
            eprintln!("cpal stream error: {err}");
        },
        None,
    )?;

    stream.play()?;

    Ok((stream, producer, sample_rate))
}
