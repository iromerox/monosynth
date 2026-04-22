/// Waveform shapes for the LFO.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub enum LfoWaveform {
    Sine,
    Triangle,
    Square,
}

/// Low-frequency oscillator. Same phase-accumulator pattern as `Oscillator`.
/// Output is in [-1.0, 1.0].
pub struct Lfo {
    phase: f32,
    rate_hz: f32,
    sample_rate: f32,
    pub waveform: LfoWaveform,
}

impl Lfo {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            phase: 0.0,
            rate_hz: 1.0,
            sample_rate,
            waveform: LfoWaveform::Sine,
        }
    }

    pub fn set_rate(&mut self, rate_hz: f32) {
        self.rate_hz = rate_hz.max(0.001);
    }

    #[allow(dead_code)]
    pub fn set_waveform(&mut self, waveform: LfoWaveform) {
        self.waveform = waveform;
    }

    /// Advance one sample and return the output in [-1.0, 1.0].
    #[inline]
    pub fn tick(&mut self) -> f32 {
        let sample = match self.waveform {
            LfoWaveform::Sine => (self.phase * std::f32::consts::TAU).sin(),
            LfoWaveform::Triangle => {
                4.0 * (self.phase - (self.phase + 0.5).floor()).abs() - 1.0
            }
            LfoWaveform::Square => {
                if self.phase < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
        };
        self.phase = (self.phase + self.rate_hz / self.sample_rate).fract();
        sample
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_period_matches_rate() {
        // At 5 Hz and sr=44100, one period = 8820 samples.
        // Over 10 periods (88200 samples), count negative-to-positive zero-crossings.
        // f32 accumulation drift over ~8820 steps is negligible.
        let sr = 44100.0_f32;
        let rate = 5.0_f32;
        let periods = 10;
        let total_samples = (sr / rate).round() as usize * periods;
        let mut lfo = Lfo::new(sr);
        lfo.set_rate(rate);
        let mut prev = lfo.tick();
        let mut crossings = 0u32;
        for _ in 1..total_samples {
            let cur = lfo.tick();
            if prev < 0.0 && cur >= 0.0 {
                crossings += 1;
            }
            prev = cur;
        }
        assert!(
            (crossings as i32 - periods as i32).abs() <= 1,
            "expected ~{periods} crossings, got {crossings}"
        );
    }

    #[test]
    fn output_in_range() {
        let mut lfo = Lfo::new(44100.0);
        lfo.set_rate(5.0);
        for _ in 0..44100 {
            let s = lfo.tick();
            assert!(s >= -1.0 && s <= 1.0, "LFO sample out of range: {s}");
        }
    }
}
