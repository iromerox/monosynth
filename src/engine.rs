use crate::{
    envelope::AdsrEnvelope,
    filter::MoogLadderFilter,
    lfo::Lfo,
    oscillator::Oscillator,
    params::{AtomicParams, ParamMessage},
};

/// The main synthesizer engine. Owns all DSP state and renders audio
/// one block at a time. Must never allocate on the audio thread.
pub struct SynthEngine {
    oscillator: Oscillator,
    filter: MoogLadderFilter,
    amp_env: AdsrEnvelope,
    filter_env: AdsrEnvelope,
    lfo: Lfo,
    #[allow(dead_code)]
    sample_rate: f32,
}

impl SynthEngine {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            oscillator: Oscillator::new(sample_rate),
            filter: MoogLadderFilter::new(sample_rate),
            amp_env: AdsrEnvelope::new(sample_rate),
            filter_env: AdsrEnvelope::new(sample_rate),
            lfo: Lfo::new(sample_rate),
            sample_rate,
        }
    }

    /// Called from the cpal data callback for each output buffer.
    ///
    /// Drains the ring-buffer consumer first, then renders sample by sample.
    /// `output` is written in place. No allocations occur in this path.
    pub fn render<C>(&mut self, output: &mut [f32], params: &AtomicParams, consumer: &mut C)
    where
        C: ringbuf::traits::Consumer<Item = ParamMessage>,
    {
        // 1. Drain discrete events (note-on, note-off, waveform change, etc.)
        while let Some(msg) = consumer.try_pop() {
            self.handle_message(msg, params);
        }

        // 2. Read continuous params once per block to minimise atomic load overhead.
        let cutoff        = params.load_cutoff().clamp(20.0, 20_000.0);
        let resonance     = params.load_resonance().clamp(0.0, 1.0);
        let env_amount    = params.load_filter_env_amount();
        let lfo_depth     = params.load_lfo_depth();
        let master_gain   = params.load_master_gain();

        self.lfo.set_rate(params.load_lfo_rate());

        // 3. Per-sample signal chain.
        for sample in output.iter_mut() {
            let lfo_val        = self.lfo.tick();
            let amp_level      = self.amp_env.tick();
            let filter_env_val = self.filter_env.tick();

            let raw            = self.oscillator.tick();

            // Modulate cutoff by both the filter envelope and the LFO.
            let mod_cutoff = (cutoff
                + filter_env_val * env_amount
                + lfo_val * lfo_depth * cutoff)
                .clamp(20.0, 20_000.0);

            let filtered       = self.filter.process(raw, mod_cutoff, resonance);
            *sample            = filtered * amp_level * master_gain;
        }
    }

    /// Handle a single discrete parameter message. Called from `render` — must not allocate.
    fn handle_message(&mut self, msg: ParamMessage, params: &AtomicParams) {
        match msg {
            ParamMessage::NoteOn { midi_note, velocity: _ } => {
                self.oscillator.set_note(midi_note);
                // Re-read ADSR params so the latest knob values take effect at note-on.
                let (a, d, s, r) = params.load_amp_adsr();
                self.amp_env.set_params(a, d, s, r);
                let (a, d, s, r) = params.load_filter_adsr();
                self.filter_env.set_params(a, d, s, r);
                self.amp_env.note_on();
                self.filter_env.note_on();
            }
            ParamMessage::NoteOff { .. } => {
                self.amp_env.note_off();
                self.filter_env.note_off();
            }
            ParamMessage::WaveformSelect(w) => {
                self.oscillator.set_waveform(w);
            }
            ParamMessage::AllNotesOff => {
                self.amp_env.note_off();
                self.filter_env.note_off();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ringbuf::HeapRb;
    use ringbuf::traits::{Producer as _, Split as _};
    use std::sync::Arc;

    #[test]
    fn render_produces_finite_output_with_note_playing() {
        let sr = 44100.0_f32;
        let params = Arc::new(AtomicParams::default());

        let rb = HeapRb::<ParamMessage>::new(16);
        let (mut producer, mut consumer) = rb.split();

        let mut engine = SynthEngine::new(sr);

        // Trigger a note (middle C = MIDI 60)
        producer
            .try_push(ParamMessage::NoteOn { midi_note: 60, velocity: 100 })
            .expect("ring buffer full");

        // Render ~10 ms of audio
        let frames = (sr * 0.01) as usize; // 441 frames
        let mut output = vec![0.0f32; frames];
        engine.render(&mut output, &params, &mut consumer);

        for (i, &s) in output.iter().enumerate() {
            assert!(s.is_finite(), "non-finite sample at frame {i}: {s}");
        }
    }

    #[test]
    fn silence_without_note() {
        let sr = 44100.0_f32;
        let params = Arc::new(AtomicParams::default());
        let rb = HeapRb::<ParamMessage>::new(16);
        let (_, mut consumer) = rb.split();

        let mut engine = SynthEngine::new(sr);
        let mut output = vec![0.0f32; 441];
        engine.render(&mut output, &params, &mut consumer);

        // Without a note-on the amp envelope stays in Idle (level = 0), so
        // the output should be all zeros.
        for (i, &s) in output.iter().enumerate() {
            assert_eq!(s, 0.0, "expected silence at frame {i}, got {s}");
        }
    }
}
