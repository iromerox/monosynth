/// Moog 4-pole ladder filter (Huovilainen non-linear model).
///
/// The signal passes through four cascaded one-pole RC stages with tanh saturation
/// and global feedback. Approximates the classic 24 dB/oct low-pass response.
///
/// No heap allocation — all state is in fixed-size arrays.
pub struct MoogLadderFilter {
    /// Integrator state for each of the four stages.
    stage: [f32; 4],
    /// tanh(stage[n]) cached from the previous tick — used as the "delay" term
    /// in each stage's difference equation.
    stage_tanh: [f32; 4],
    sample_rate: f32,
    /// Last seen parameters — used to skip recomputing coefficients each sample.
    last_cutoff: f32,
    last_resonance: f32,
    /// Pre-computed per-tick coefficients.
    p: f32,  // frequency coefficient
    k: f32,  // feedback (resonance) gain; k=4 → self-oscillation
}

impl MoogLadderFilter {
    pub fn new(sample_rate: f32) -> Self {
        let mut f = Self {
            stage: [0.0; 4],
            stage_tanh: [0.0; 4],
            sample_rate,
            last_cutoff: -1.0,
            last_resonance: -1.0,
            p: 0.0,
            k: 0.0,
        };
        f.update_coefficients(1000.0, 0.0);
        f
    }

    fn update_coefficients(&mut self, cutoff_hz: f32, resonance: f32) {
        self.last_cutoff = cutoff_hz;
        self.last_resonance = resonance;

        // Normalise cutoff to [0, 0.5) of the sample rate, then apply the
        // frequency pre-warping from the Huovilainen model.
        let f_norm = (cutoff_hz / self.sample_rate).clamp(0.0, 0.499);
        // p ≈ 2 * f_norm * (1.8 - 0.8 * 2 * f_norm) — standard approximation
        let f2 = 2.0 * f_norm;
        self.p = f2 * (1.8 - 0.8 * f2);
        // k=4 is the self-oscillation boundary; scale resonance to [0, 4)
        self.k = 4.0 * resonance.clamp(0.0, 0.999);
    }

    /// Process a single sample.
    ///
    /// `cutoff_hz`: 20 – 20 000 Hz
    /// `resonance`: 0.0 (none) – 1.0 (self-oscillation)
    #[inline]
    pub fn process(&mut self, input: f32, cutoff_hz: f32, resonance: f32) -> f32 {
        if (cutoff_hz - self.last_cutoff).abs() > 0.5
            || (resonance - self.last_resonance).abs() > 0.001
        {
            self.update_coefficients(cutoff_hz, resonance);
        }

        let p = self.p;
        let k = self.k;

        // 2× oversampling — iterate twice, output the second result.
        let mut out = 0.0_f32;
        for _ in 0..2 {
            // Global feedback from the last stage with tanh saturation on the input.
            let x = (input - k * self.stage[3]).clamp(-8.0, 8.0);
            let x_tanh = x.tanh();

            // Each stage: new_y = y + p * (tanh(input_to_stage) - tanh(prev_y))
            // stage_tanh[n] holds tanh(stage[n]) from the END of the last tick,
            // which is the "delay" term for this tick.
            let new0 = self.stage[0] + p * (x_tanh           - self.stage_tanh[0]);
            let t0   = new0.tanh();
            let new1 = self.stage[1] + p * (t0                - self.stage_tanh[1]);
            let t1   = new1.tanh();
            let new2 = self.stage[2] + p * (t1                - self.stage_tanh[2]);
            let t2   = new2.tanh();
            let new3 = self.stage[3] + p * (t2                - self.stage_tanh[3]);
            let t3   = new3.tanh();

            self.stage[0] = new0;
            self.stage[1] = new1;
            self.stage[2] = new2;
            self.stage[3] = new3;

            // Cache tanh values for the next tick.
            self.stage_tanh[0] = t0;
            self.stage_tanh[1] = t1;
            self.stage_tanh[2] = t2;
            self.stage_tanh[3] = t3;

            out = new3;
        }
        out
    }

    /// Reset all integrator state.
    #[allow(dead_code)]
    pub fn reset(&mut self) {
        self.stage = [0.0; 4];
        self.stage_tanh = [0.0; 4];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(samples: &[f32]) -> f32 {
        let sum_sq: f32 = samples.iter().map(|s| s * s).sum();
        (sum_sq / samples.len() as f32).sqrt()
    }

    fn sine_tone(freq_hz: f32, sample_rate: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| (i as f32 * freq_hz / sample_rate * std::f32::consts::TAU).sin())
            .collect()
    }

    #[test]
    fn lowpass_attenuates_above_cutoff() {
        // Pass tones at 200 Hz and 2000 Hz through a 500 Hz cutoff filter.
        // The 2 kHz tone (2 octaves above cutoff) should be much quieter at output.
        let sr = 44100.0_f32;
        let cutoff = 500.0_f32;
        let resonance = 0.0_f32;
        let n = 8192_usize;

        let low_in = sine_tone(200.0, sr, n);
        let high_in = sine_tone(2000.0, sr, n);

        let mut filter = MoogLadderFilter::new(sr);
        let mut low_out = vec![0.0f32; n];
        filter.reset();
        for (i, &s) in low_in.iter().enumerate() {
            low_out[i] = filter.process(s, cutoff, resonance);
        }

        let mut high_out = vec![0.0f32; n];
        filter.reset();
        for (i, &s) in high_in.iter().enumerate() {
            high_out[i] = filter.process(s, cutoff, resonance);
        }

        let low_rms = rms(&low_out[512..]);
        let high_rms = rms(&high_out[512..]);

        // Expect at least 10× RMS ratio (≈ 20 dB) between the two tones.
        assert!(
            low_rms > 10.0 * high_rms,
            "low_rms={low_rms:.5}, high_rms={high_rms:.5} — expected ≥10× ratio"
        );
    }

    #[test]
    fn no_nan_or_inf() {
        let sr = 44100.0_f32;
        let mut filter = MoogLadderFilter::new(sr);
        for i in 0..4410 {
            let t = i as f32 / 4410.0;
            let cutoff = 20.0 + t * (20_000.0 - 20.0);
            let resonance = t;
            let input = (i as f32 * 440.0 / sr * std::f32::consts::TAU).sin();
            let out = filter.process(input, cutoff, resonance);
            assert!(out.is_finite(), "non-finite output at i={i}: {out}");
        }
    }
}
