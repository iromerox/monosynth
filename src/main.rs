mod audio;
mod engine;
mod envelope;
mod error;
mod filter;
mod lfo;
mod oscillator;
mod params;

use std::io::{self, BufRead};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use ringbuf::traits::Producer as _;

use crate::oscillator::Waveform;
use crate::params::{AtomicParams, ParamMessage};

// ── note name parser ─────────────────────────────────────────────────────────

/// Parse a note string into a MIDI note number (0–127).
///
/// Accepts:
/// - bare MIDI integers: `"60"`, `"69"`
/// - note names with octave: `"C4"`, `"A#4"`, `"Bb3"`, `"G#-1"`, `"c4"`
///
/// Middle C = C4 = MIDI 60; A4 = 69.
fn parse_note(s: &str) -> Option<u8> {
    let s = s.trim();

    // Try plain integer first.
    if let Ok(n) = s.parse::<i32>() {
        return u8::try_from(n.clamp(0, 127)).ok();
    }

    // Note name: letter [accidental] octave
    // e.g. "C4", "A#4", "Bb3", "G#-1"
    let s_upper = s.to_uppercase();
    let mut chars = s_upper.chars();

    let letter = chars.next()?;
    let semitone = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };

    let rest: String = chars.collect();
    let (accidental, octave_str) = if let Some(s) = rest.strip_prefix('#') {
        (1_i32, s)
    } else if let Some(s) = rest.strip_prefix('B') {
        (-1_i32, s)
    } else {
        (0_i32, rest.as_str())
    };

    let octave: i32 = octave_str.parse().ok()?;
    let midi = (octave + 1) * 12 + semitone + accidental;
    u8::try_from(midi.clamp(0, 127)).ok()
}

// ── helpers ──────────────────────────────────────────────────────────────────

fn parse_f32(s: &str, label: &str) -> Option<f32> {
    match s.trim().parse::<f32>() {
        Ok(v) => Some(v),
        Err(_) => { eprintln!("usage: {} <number>", label); None }
    }
}

fn store_f32(atomic: &atomic_float::AtomicF32, val: f32, lo: f32, hi: f32, label: &str) {
    let v = val.clamp(lo, hi);
    atomic.store(v, Ordering::Relaxed);
    println!("{label} → {v:.4}");
}

// ── main ─────────────────────────────────────────────────────────────────────

fn print_help() {
    println!("─────────────────────────────────────────");
    println!(" Note");
    println!("  p <note>     play note (NoteOn)");
    println!("               <note>: MIDI number OR name, e.g. 60 / C4 / A#3 / Bb5");
    println!("  p            stop (NoteOff for the current note)");
    println!(" Sound");
    println!("  c <hz>       filter cutoff  (20–20000)");
    println!("  r <0..1>     resonance");
    println!("  g <0..1>     master gain");
    println!("  w <shape>    waveform: saw | sqr | tri | sin");
    println!(" Amp envelope");
    println!("  aa <s>       attack  time (seconds)");
    println!("  ad <s>       decay   time");
    println!("  as <0..1>    sustain level");
    println!("  ar <s>       release time");
    println!(" Filter envelope");
    println!("  fa <s>       filter attack  time");
    println!("  fd <s>       filter decay   time");
    println!("  fs <0..1>    filter sustain level");
    println!("  fr <s>       filter release time");
    println!("  fe <hz>      filter env amount (Hz of cutoff modulation)");
    println!(" LFO");
    println!("  lr <hz>      LFO rate");
    println!("  ld <0..1>    LFO depth (fraction of cutoff)");
    println!("  q            quit   |   h  help");
    println!("─────────────────────────────────────────");
}

fn main() -> Result<(), error::SynthError> {
    let params = Arc::new(AtomicParams::default());

    let (stream, mut producer, sample_rate) = audio::build_stream(Arc::clone(&params))?;
    let _stream = stream; // keep alive

    println!("monosynth ready  (sample rate: {sample_rate} Hz)");
    print_help();

    // The MIDI note currently held (so bare `p` knows what to release).
    let mut current_note: Option<u8> = None;

    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let trimmed = line.trim().to_string();
        let parts: Vec<&str> = trimmed.splitn(2, ' ').collect();

        match parts.as_slice() {
            // ── note control ──────────────────────────────────────────────
            ["p"] => {
                if let Some(note) = current_note.take() {
                    let _ = producer.try_push(ParamMessage::NoteOff { midi_note: note });
                    println!("note-off {note}  (release stage)");
                } else {
                    eprintln!("no note playing");
                }
            }
            ["p", note_str] => {
                if let Some(midi) = parse_note(note_str) {
                    // If a note is already held, release it first (legato).
                    if let Some(prev) = current_note {
                        let _ = producer.try_push(ParamMessage::NoteOff { midi_note: prev });
                    }
                    let _ = producer.try_push(ParamMessage::NoteOn { midi_note: midi, velocity: 100 });
                    current_note = Some(midi);
                    println!("note-on  {midi}  (attack → decay → sustain)");
                } else {
                    eprintln!("unrecognised note: {note_str}  (try '60', 'C4', 'A#3')");
                }
            }

            // ── sound ─────────────────────────────────────────────────────
            ["c", val] => {
                if let Some(v) = parse_f32(val, "c") {
                    store_f32(&params.cutoff_hz, v, 20.0, 20_000.0, "cutoff");
                }
            }
            ["r", val] => {
                if let Some(v) = parse_f32(val, "r") {
                    store_f32(&params.resonance, v, 0.0, 1.0, "resonance");
                }
            }
            ["g", val] => {
                if let Some(v) = parse_f32(val, "g") {
                    store_f32(&params.master_gain, v, 0.0, 1.0, "master gain");
                }
            }
            ["w", shape] => {
                let wf = match *shape {
                    "saw" => Some(Waveform::Sawtooth),
                    "sqr" => Some(Waveform::Square),
                    "tri" => Some(Waveform::Triangle),
                    "sin" => Some(Waveform::Sine),
                    other => { eprintln!("unknown waveform '{other}': try saw / sqr / tri / sin"); None }
                };
                if let Some(w) = wf {
                    let _ = producer.try_push(ParamMessage::WaveformSelect(w));
                    println!("waveform → {shape}");
                }
            }

            // ── amp envelope ──────────────────────────────────────────────
            ["aa", val] => {
                if let Some(v) = parse_f32(val, "aa") {
                    store_f32(&params.amp_attack_s, v, 0.001, 10.0, "amp attack");
                }
            }
            ["ad", val] => {
                if let Some(v) = parse_f32(val, "ad") {
                    store_f32(&params.amp_decay_s, v, 0.001, 10.0, "amp decay");
                }
            }
            ["as", val] => {
                if let Some(v) = parse_f32(val, "as") {
                    store_f32(&params.amp_sustain, v, 0.0, 1.0, "amp sustain");
                }
            }
            ["ar", val] => {
                if let Some(v) = parse_f32(val, "ar") {
                    store_f32(&params.amp_release_s, v, 0.001, 20.0, "amp release");
                }
            }

            // ── filter envelope ───────────────────────────────────────────
            ["fa", val] => {
                if let Some(v) = parse_f32(val, "fa") {
                    store_f32(&params.filter_attack_s, v, 0.001, 10.0, "filter attack");
                }
            }
            ["fd", val] => {
                if let Some(v) = parse_f32(val, "fd") {
                    store_f32(&params.filter_decay_s, v, 0.001, 10.0, "filter decay");
                }
            }
            ["fs", val] => {
                if let Some(v) = parse_f32(val, "fs") {
                    store_f32(&params.filter_sustain, v, 0.0, 1.0, "filter sustain");
                }
            }
            ["fr", val] => {
                if let Some(v) = parse_f32(val, "fr") {
                    store_f32(&params.filter_release_s, v, 0.001, 20.0, "filter release");
                }
            }
            ["fe", val] => {
                if let Some(v) = parse_f32(val, "fe") {
                    store_f32(&params.filter_env_amount, v, 0.0, 20_000.0, "filter env amount");
                }
            }

            // ── LFO ───────────────────────────────────────────────────────
            ["lr", val] => {
                if let Some(v) = parse_f32(val, "lr") {
                    store_f32(&params.lfo_rate_hz, v, 0.01, 20.0, "LFO rate");
                }
            }
            ["ld", val] => {
                if let Some(v) = parse_f32(val, "ld") {
                    store_f32(&params.lfo_depth, v, 0.0, 1.0, "LFO depth");
                }
            }

            // ── meta ──────────────────────────────────────────────────────
            ["h"] | ["help"] => print_help(),
            ["q"] | ["quit"] => break,
            [other, ..] => eprintln!("unknown command '{other}'  (type 'h' for help)"),
            [] => {}
        }
    }

    // Clean up: release any held note so the release tail plays out.
    if let Some(note) = current_note {
        let _ = producer.try_push(ParamMessage::NoteOff { midi_note: note });
        // Give the release stage a moment to play before the stream drops.
        std::thread::sleep(std::time::Duration::from_millis(500));
    }

    println!("bye");
    Ok(())
}

// ── tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::parse_note;

    #[test]
    fn parse_midi_integer() {
        assert_eq!(parse_note("60"), Some(60));
        assert_eq!(parse_note("0"),  Some(0));
        assert_eq!(parse_note("127"), Some(127));
        assert_eq!(parse_note("200"), Some(127)); // clamped
    }

    #[test]
    fn parse_note_names() {
        assert_eq!(parse_note("C4"),  Some(60));
        assert_eq!(parse_note("A4"),  Some(69));
        assert_eq!(parse_note("A#4"), Some(70));
        assert_eq!(parse_note("Bb4"), Some(70));
        assert_eq!(parse_note("G#3"), Some(56));
        assert_eq!(parse_note("c4"),  Some(60)); // lowercase
    }

    #[test]
    fn parse_invalid() {
        assert_eq!(parse_note("X4"),  None);
        assert_eq!(parse_note(""),    None);
        assert_eq!(parse_note("foo"), None);
    }
}
