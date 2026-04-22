/// Available waveform shapes for the oscillator or LFO.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Waveform {
    Sawtooth,
    Square,
    Triangle,
    Sine,
}

/// Phase-accumulator oscillator. Holds no heap state.
pub struct Oscillator {
    phase: f32,
    frequency: f32,
    sample_rate: f32,
    pub waveform: Waveform,
}

impl Oscillator {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            phase: 0.0,
            frequency: 440.0,
            sample_rate,
            waveform: Waveform::Sawtooth,
        }
    }

    /// Set frequency from a MIDI note number (0–127). A4 = 69 = 440 Hz.
    pub fn set_note(&mut self, midi_note: u8) {
        self.frequency = 440.0 * 2f32.powf((midi_note as f32 - 69.0) / 12.0);
    }

    pub fn set_waveform(&mut self, waveform: Waveform) {
        self.waveform = waveform;
    }

    /// Advance phase and return the next sample in [-1.0, 1.0].
    /// No allocation, no branching on wrap (uses `.fract()`).
    #[inline]
    pub fn tick(&mut self) -> f32 {
        let sample = match self.waveform {
            Waveform::Sawtooth => 2.0 * self.phase - 1.0,
            Waveform::Square => {
                if self.phase < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            Waveform::Triangle => {
                4.0 * (self.phase - (self.phase + 0.5).floor()).abs() - 1.0
            }
            Waveform::Sine => (self.phase * std::f32::consts::TAU).sin(),
        };
        self.phase = (self.phase + self.frequency / self.sample_rate).fract();
        sample
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sawtooth_output_in_range() {
        let mut osc = Oscillator::new(44100.0);
        osc.set_note(69); // 440 Hz
        for _ in 0..44100 {
            let s = osc.tick();
            assert!(s >= -1.0 && s <= 1.0, "sample out of range: {s}");
        }
    }

    #[test]
    fn set_note_sets_correct_frequency() {
        // A4 = 69 → 440 Hz. Count sawtooth resets (phase wraps) over 1 second.
        // With sr=44100 and f=440 we expect exactly 440 complete cycles.
        let sr = 44100.0_f32;
        let mut osc = Oscillator::new(sr);
        osc.set_note(69);
        let mut prev = osc.tick();
        let mut wraps = 0u32;
        for _ in 1..44100 {
            let cur = osc.tick();
            // A wrap is a large negative jump (sawtooth resets from ~+1 to ~-1)
            if cur - prev < -1.5 {
                wraps += 1;
            }
            prev = cur;
        }
        // Allow ±1 cycle tolerance for integer sample rounding
        assert!(
            (wraps as i32 - 440).abs() <= 1,
            "expected ~440 cycles, got {wraps}"
        );
    }

    #[test]
    fn square_is_bipolar() {
        let mut osc = Oscillator::new(44100.0);
        osc.set_note(69);
        osc.set_waveform(Waveform::Square);
        let mut saw_hi = false;
        let mut saw_lo = false;
        for _ in 0..1000 {
            let s = osc.tick();
            if s > 0.5 {
                saw_hi = true;
            }
            if s < -0.5 {
                saw_lo = true;
            }
        }
        assert!(saw_hi && saw_lo);
    }
}
