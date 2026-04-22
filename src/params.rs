use std::sync::Arc;
use std::sync::atomic::Ordering;

use atomic_float::AtomicF32;

use crate::oscillator::Waveform;

/// All continuously varying synth parameters as atomics, safe to share across threads.
/// The audio thread reads these with `Ordering::Relaxed` once per render block.
/// The main thread writes with `Ordering::Relaxed`.
pub struct AtomicParams {
    // Filter
    pub cutoff_hz: AtomicF32,        // 20 – 20 000 Hz
    pub resonance: AtomicF32,        // 0.0 – 1.0
    pub filter_env_amount: AtomicF32, // Hz of additional cutoff from filter envelope

    // LFO
    pub lfo_rate_hz: AtomicF32,
    pub lfo_depth: AtomicF32,        // fractional depth applied to cutoff

    // Amp ADSR (times in seconds, sustain in 0–1)
    pub amp_attack_s: AtomicF32,
    pub amp_decay_s: AtomicF32,
    pub amp_sustain: AtomicF32,
    pub amp_release_s: AtomicF32,

    // Filter ADSR
    pub filter_attack_s: AtomicF32,
    pub filter_decay_s: AtomicF32,
    pub filter_sustain: AtomicF32,
    pub filter_release_s: AtomicF32,

    // Output
    pub master_gain: AtomicF32,      // linear gain applied after filter
}

impl Default for AtomicParams {
    fn default() -> Self {
        Self {
            cutoff_hz:          AtomicF32::new(4000.0),
            resonance:          AtomicF32::new(0.3),
            filter_env_amount:  AtomicF32::new(2000.0),
            lfo_rate_hz:        AtomicF32::new(0.5),
            lfo_depth:          AtomicF32::new(0.0),
            amp_attack_s:       AtomicF32::new(0.01),
            amp_decay_s:        AtomicF32::new(0.1),
            amp_sustain:        AtomicF32::new(0.7),
            amp_release_s:      AtomicF32::new(0.3),
            filter_attack_s:    AtomicF32::new(0.05),
            filter_decay_s:     AtomicF32::new(0.2),
            filter_sustain:     AtomicF32::new(0.3),
            filter_release_s:   AtomicF32::new(0.4),
            master_gain:        AtomicF32::new(0.5),
        }
    }
}

impl AtomicParams {
    pub fn load_cutoff(&self)           -> f32 { self.cutoff_hz.load(Ordering::Relaxed) }
    pub fn load_resonance(&self)        -> f32 { self.resonance.load(Ordering::Relaxed) }
    pub fn load_filter_env_amount(&self)-> f32 { self.filter_env_amount.load(Ordering::Relaxed) }
    pub fn load_lfo_rate(&self)         -> f32 { self.lfo_rate_hz.load(Ordering::Relaxed) }
    pub fn load_lfo_depth(&self)        -> f32 { self.lfo_depth.load(Ordering::Relaxed) }
    pub fn load_master_gain(&self)      -> f32 { self.master_gain.load(Ordering::Relaxed) }

    pub fn load_amp_adsr(&self) -> (f32, f32, f32, f32) {
        (
            self.amp_attack_s.load(Ordering::Relaxed),
            self.amp_decay_s.load(Ordering::Relaxed),
            self.amp_sustain.load(Ordering::Relaxed),
            self.amp_release_s.load(Ordering::Relaxed),
        )
    }

    pub fn load_filter_adsr(&self) -> (f32, f32, f32, f32) {
        (
            self.filter_attack_s.load(Ordering::Relaxed),
            self.filter_decay_s.load(Ordering::Relaxed),
            self.filter_sustain.load(Ordering::Relaxed),
            self.filter_release_s.load(Ordering::Relaxed),
        )
    }
}

/// Thread-safe shared handle to all synth parameters.
pub type SharedParams = Arc<AtomicParams>;

/// Discrete event messages sent from the main thread to the audio thread
/// via a lock-free ring buffer. Never heap-allocates after initial setup.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub enum ParamMessage {
    NoteOn { midi_note: u8, velocity: u8 },
    NoteOff { midi_note: u8 },
    WaveformSelect(Waveform),
    AllNotesOff,
}
