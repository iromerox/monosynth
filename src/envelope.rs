/// ADSR stage state machine.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EnvelopeStage {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

/// Linear ADSR envelope generator. No heap allocation.
/// Output level is in [0.0, 1.0].
pub struct AdsrEnvelope {
    stage: EnvelopeStage,
    level: f32,
    attack_rate: f32,  // level delta per sample during Attack
    decay_rate: f32,   // level delta per sample during Decay
    sustain_level: f32,
    release_rate: f32, // level delta per sample during Release
    sample_rate: f32,
}

impl AdsrEnvelope {
    pub fn new(sample_rate: f32) -> Self {
        let mut env = Self {
            stage: EnvelopeStage::Idle,
            level: 0.0,
            attack_rate: 0.0,
            decay_rate: 0.0,
            sustain_level: 0.7,
            release_rate: 0.0,
            sample_rate,
        };
        env.set_params(0.01, 0.1, 0.7, 0.3);
        env
    }

    /// Set ADSR times (in seconds) and sustain level [0.0, 1.0].
    /// Rates are 1/(time * sample_rate), clamped to at least 1 sample.
    pub fn set_params(&mut self, attack_s: f32, decay_s: f32, sustain: f32, release_s: f32) {
        self.attack_rate = 1.0 / (attack_s * self.sample_rate).max(1.0);
        self.decay_rate = 1.0 / (decay_s * self.sample_rate).max(1.0);
        self.sustain_level = sustain.clamp(0.0, 1.0);
        self.release_rate = 1.0 / (release_s * self.sample_rate).max(1.0);
    }

    pub fn note_on(&mut self) {
        self.stage = EnvelopeStage::Attack;
    }

    pub fn note_off(&mut self) {
        if self.stage != EnvelopeStage::Idle {
            self.stage = EnvelopeStage::Release;
        }
    }

    /// Advance one sample and return the current output level.
    #[inline]
    pub fn tick(&mut self) -> f32 {
        match self.stage {
            EnvelopeStage::Idle => {}
            EnvelopeStage::Attack => {
                self.level += self.attack_rate;
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = EnvelopeStage::Decay;
                }
            }
            EnvelopeStage::Decay => {
                self.level -= self.decay_rate;
                if self.level <= self.sustain_level {
                    self.level = self.sustain_level;
                    self.stage = EnvelopeStage::Sustain;
                }
            }
            EnvelopeStage::Sustain => {}
            EnvelopeStage::Release => {
                self.level -= self.release_rate;
                if self.level <= 0.0 {
                    self.level = 0.0;
                    self.stage = EnvelopeStage::Idle;
                }
            }
        }
        self.level
    }

    #[allow(dead_code)]
    pub fn is_idle(&self) -> bool {
        self.stage == EnvelopeStage::Idle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attack_reaches_one() {
        let sr = 44100.0_f32;
        let mut env = AdsrEnvelope::new(sr);
        env.set_params(0.1, 0.1, 0.5, 0.1); // 100 ms attack
        env.note_on();
        let attack_samples = (0.1 * sr).ceil() as usize + 10;
        let mut peak = 0.0_f32;
        for _ in 0..attack_samples {
            peak = peak.max(env.tick());
        }
        assert!((peak - 1.0).abs() < 1e-4, "peak should reach 1.0, got {peak}");
    }

    #[test]
    fn release_reaches_zero() {
        let sr = 44100.0_f32;
        let mut env = AdsrEnvelope::new(sr);
        env.set_params(0.001, 0.001, 0.7, 0.1); // very fast A/D, 100 ms release
        env.note_on();
        // tick through attack + decay + sustain
        for _ in 0..((0.05 * sr) as usize) {
            env.tick();
        }
        env.note_off();
        let release_samples = (0.1 * sr).ceil() as usize + 10;
        for _ in 0..release_samples {
            env.tick();
        }
        assert!(env.is_idle(), "envelope should be idle after release");
        assert!(env.level < 1e-4, "level should be ~0 after release, got {}", env.level);
    }

    #[test]
    fn stage_progression() {
        let sr = 1000.0_f32; // small sr to keep test fast
        let mut env = AdsrEnvelope::new(sr);
        env.set_params(0.01, 0.01, 0.5, 0.01);
        env.note_on();
        assert_eq!(env.stage, EnvelopeStage::Attack);

        // tick through attack
        for _ in 0..20 {
            env.tick();
        }
        // should be in Decay or Sustain by now
        assert!(
            env.stage == EnvelopeStage::Decay || env.stage == EnvelopeStage::Sustain,
            "expected Decay or Sustain, got {:?}",
            env.stage
        );
    }
}
