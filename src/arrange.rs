//! Turns a short sketch — chords, a melody, a groove — into a whole pattern: voices the chords,
//! glides between them, adds echo, vibrato, accents and stereo.

use serde::Deserialize;

use crate::kit;
use crate::module::{Cell, Note, Pattern, ROWS, Sample};
use crate::wave::{self, Shape};

pub const CHANNELS: usize = 12;
const BARS: usize = 4;
pub const STEPS: usize = ROWS / BARS;

const KICK: usize = 0;
const SNARE: usize = 1;
const HAT: usize = 2;
const BASS: usize = 3;
const ARPEGGIO: usize = 4;
const ARPEGGIO_ECHO: usize = 5;
const LEAD: usize = 6;
const STRINGS: [usize; 3] = [7, 8, 9];
const LEAD_ECHO: usize = 10;
/// Clap, crash and toms.
const EXTRA: usize = 11;

const ECHO_DELAY: usize = 3;
const CENTRE: u8 = 0x80;
/// Drums sound natural at C-2, the semitone 12.
const NATURAL: usize = 12;
/// Chords are gathered into the octave above this semitone, so that neighbours stay close.
const CHORD_FLOOR: usize = 7;

const SLIDE_TO_NOTE: u8 = 0x3;
const VIBRATO: u8 = 0x4;
const PAN: u8 = 0x8;
const SLIDE_VOLUME: u8 = 0xA;
const VOLUME: u8 = 0xC;
const TEMPO: u8 = 0xF;

/// What a composer, human or not, has to decide.
#[derive(Clone, Debug, Deserialize)]
pub struct Sketch {
    tempo: Bpm,
    bars: [Bar; BARS],
    lead: Lead,
    /// Tones of the chord from low to high, one per step, over and over. No tones, no arpeggio.
    arpeggio: Vec<Option<Tone>>,
    bass: Vec<BassNote>,
    strings: bool,
    kick: Vec<Step>,
    snare: Vec<Step>,
    clap: Vec<Step>,
    closed_hat: Vec<Step>,
    open_hat: Vec<Step>,
    crash: bool,
    fill: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct Bar {
    root: Root,
    quality: Quality,
    melody: Vec<MelodyNote>,
}

#[derive(Clone, Debug, Deserialize)]
struct MelodyNote {
    step: Step,
    note: Pitch,
    /// In steps; may reach into the next bars.
    length: usize,
}

#[derive(Clone, Debug, Deserialize)]
struct BassNote {
    step: Step,
    tone: BassTone,
    length: usize,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum BassTone {
    Root,
    Fifth,
    Octave,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Quality {
    Major,
    Minor,
    Sus2,
    Sus4,
    Diminished,
    Major7,
    Minor7,
    Dominant7,
}

impl Quality {
    /// Semitones from the root; the third one is always the fifth.
    fn intervals(self) -> &'static [usize] {
        match self {
            Self::Major => &[0, 4, 7],
            Self::Minor => &[0, 3, 7],
            Self::Sus2 => &[0, 2, 7],
            Self::Sus4 => &[0, 5, 7],
            Self::Diminished => &[0, 3, 6],
            Self::Major7 => &[0, 4, 7, 11],
            Self::Minor7 => &[0, 3, 7, 10],
            Self::Dominant7 => &[0, 4, 7, 10],
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Lead {
    Square,
    Saw,
    Triangle,
    Organ,
    Bell,
    Pluck,
}

impl Lead {
    fn sound(self) -> Sound {
        match self {
            Self::Square => Sound::Wave(Shape::Square, "lead square", 24),
            Self::Saw => Sound::Wave(Shape::Saw, "lead saw", 26),
            Self::Triangle => Sound::Wave(Shape::Triangle, "lead triangle", 44),
            Self::Organ => Sound::Kit("organ", 34),
            Self::Bell => Sound::Kit("bell", 40),
            Self::Pluck => Sound::Kit("pluck", 50),
        }
    }
}

/// A place within a bar.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(try_from = "usize")]
struct Step(usize);

impl TryFrom<usize> for Step {
    type Error = String;

    fn try_from(step: usize) -> Result<Self, String> {
        (step < STEPS)
            .then_some(Self(step))
            .ok_or_else(|| format!("step {step} is outside the bar"))
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(try_from = "usize")]
struct Tone(usize);

impl TryFrom<usize> for Tone {
    type Error = String;

    fn try_from(tone: usize) -> Result<Self, String> {
        (tone < 4)
            .then_some(Self(tone))
            .ok_or_else(|| format!("chords have no tone {tone}"))
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(try_from = "u8")]
struct Bpm(u8);

impl TryFrom<u8> for Bpm {
    type Error = String;

    fn try_from(bpm: u8) -> Result<Self, String> {
        // Smaller values of the effect mean something else.
        (bpm >= 0x20)
            .then_some(Self(bpm))
            .ok_or_else(|| format!("tempo {bpm} is too slow"))
    }
}

/// A semitone above C-1, written like `A-2`.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(try_from = "String")]
struct Pitch(usize);

impl TryFrom<String> for Pitch {
    type Error = String;

    fn try_from(name: String) -> Result<Self, String> {
        Note::names()
            .position(|known| known == name)
            .map(Self)
            .ok_or_else(|| format!("unknown note {name}"))
    }
}

/// A semitone above C, written like `A` or `C#`.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(try_from = "String")]
struct Root(usize);

impl TryFrom<String> for Root {
    type Error = String;

    fn try_from(name: String) -> Result<Self, String> {
        Note::names()
            .take(12)
            .position(|known| known.trim_end_matches(['-', '1']) == name)
            .map(Self)
            .ok_or_else(|| format!("unknown root {name}"))
    }
}

/// A pattern and the sounds it needs: sample N of its cells is `sounds[N - 1]`.
pub struct Arrangement {
    pub pattern: Pattern,
    pub sounds: Vec<Sample>,
}

#[derive(Clone, Copy)]
enum Sound {
    /// A ready sound and its volume in the mix.
    Kit(&'static str, u8),
    Wave(Shape, &'static str, u8),
}

/// `with_tempo` makes the pattern set its own tempo instead of keeping the one of the song.
pub fn arrange(sketch: &Sketch, with_tempo: bool) -> Arrangement {
    let mut score = Score::new();
    score.drums(sketch);
    score.bass(sketch);
    score.arpeggio(sketch);
    if sketch.strings {
        score.strings(sketch);
    }
    score.melody(sketch);
    for channel in [KICK, SNARE, BASS, LEAD, EXTRA] {
        score.centre(channel);
    }
    // Looped sounds of the pattern before must not ring through this one.
    for channel in [BASS, LEAD, LEAD_ECHO].into_iter().chain(STRINGS) {
        if score.pattern.cell(0, channel).is_empty() {
            score.effect(0, channel, VOLUME, 0);
        }
    }
    if with_tempo {
        // The echo is late, so its first row is always free.
        score.effect(0, ARPEGGIO_ECHO, TEMPO, sketch.tempo.0);
    }
    Arrangement {
        pattern: score.pattern,
        sounds: score.sounds,
    }
}

/// A note of a single voice. `row` and `length` count from the start of the pattern.
#[derive(Clone, Copy)]
struct Held {
    row: usize,
    semitone: usize,
    length: usize,
}

struct Score {
    pattern: Pattern,
    sounds: Vec<Sample>,
    kit: Vec<Sample>,
}

impl Score {
    fn new() -> Self {
        Self {
            pattern: Pattern::new(CHANNELS),
            sounds: Vec::new(),
            kit: kit::module().samples,
        }
    }

    /// The number of the sound in the cells.
    fn sound(&mut self, sound: Sound) -> u8 {
        let made = match sound {
            Sound::Kit(name, volume) => self
                .kit
                .iter()
                .find(|sample| sample.name == name)
                .map(|sample| Sample {
                    volume,
                    ..sample.clone()
                })
                .unwrap_or_default(),
            Sound::Wave(shape, name, volume) => {
                let data = wave::generate(shape, 32);
                Sample {
                    name: name.to_owned(),
                    volume,
                    loop_len: data.len(),
                    data: data.into(),
                    ..Sample::default()
                }
            }
        };
        let known = self.sounds.iter().position(|sound| *sound == made);
        let index = known.unwrap_or_else(|| {
            self.sounds.push(made);
            self.sounds.len() - 1
        });
        index as u8 + 1
    }

    fn note(&mut self, row: usize, channel: usize, semitone: usize, sample: u8) {
        if let Some(note) = Note::new(semitone) {
            *self.pattern.cell_mut(row, channel) = Cell {
                period: note.period(),
                sample,
                ..Cell::default()
            };
        }
    }

    fn effect(&mut self, row: usize, channel: usize, effect: u8, param: u8) {
        let cell = self.pattern.cell_mut(row, channel);
        (cell.effect, cell.param) = (effect, param);
    }

    /// Moves a channel to the middle, starting with its first note that has no other effect.
    fn centre(&mut self, channel: usize) {
        let free = (0..ROWS).find(|&row| {
            let cell = self.pattern.cell(row, channel);
            cell.period > 0 && !cell.has_effect()
        });
        if let Some(row) = free {
            self.effect(row, channel, PAN, CENTRE);
        }
    }

    fn drums(&mut self, sketch: &Sketch) {
        let lanes = [
            (&sketch.kick, KICK, Sound::Kit("kick", 64)),
            (&sketch.snare, SNARE, Sound::Kit("snare", 44)),
            (&sketch.closed_hat, HAT, Sound::Kit("hat closed", 20)),
            (&sketch.open_hat, HAT, Sound::Kit("hat open", 20)),
            (&sketch.clap, EXTRA, Sound::Kit("clap", 30)),
        ];
        for (steps, channel, sound) in lanes {
            if steps.is_empty() {
                continue;
            }
            let sample = self.sound(sound);
            for bar in 0..BARS {
                for &Step(step) in steps {
                    let row = bar * STEPS + step;
                    self.note(row, channel, NATURAL, sample);
                    if channel == HAT {
                        let volume = match step % 4 {
                            2 => 20,
                            0 => 14,
                            _ => 8,
                        };
                        self.effect(row, channel, VOLUME, volume);
                    }
                }
            }
        }
        if sketch.fill {
            self.fill();
        }
        if sketch.crash {
            let crash = self.sound(Sound::Kit("crash", 26));
            self.note(0, EXTRA, NATURAL, crash);
        }
    }

    /// A growing snare roll with falling toms at the very end.
    fn fill(&mut self) {
        let snare = self.sound(Sound::Kit("snare", 44));
        for (index, volume) in [24, 30, 38, 44, 52, 60].into_iter().enumerate() {
            let row = ROWS - 6 + index;
            self.note(row, SNARE, NATURAL, snare);
            self.effect(row, SNARE, VOLUME, volume);
        }
        let tom = self.sound(Sound::Kit("tom", 46));
        for (index, semitone) in [17, 15, 12, 8].into_iter().enumerate() {
            self.note(ROWS - 4 + index, EXTRA, semitone, tom);
        }
    }

    fn bass(&mut self, sketch: &Sketch) {
        if sketch.bass.is_empty() {
            return;
        }
        let sample = self.sound(Sound::Kit("bass", 46));
        let mut notes = Vec::new();
        for (index, bar) in sketch.bars.iter().enumerate() {
            for note in &sketch.bass {
                let above = match note.tone {
                    BassTone::Root => 0,
                    BassTone::Fifth => bar.quality.intervals()[2],
                    BassTone::Octave => 12,
                };
                notes.push(Held {
                    row: index * STEPS + note.step.0,
                    semitone: bar.root.0 + above,
                    // The next bar has another chord.
                    length: note.length.min(STEPS - note.step.0),
                });
            }
        }
        self.voice(BASS, notes, sample, None);
    }

    fn arpeggio(&mut self, sketch: &Sketch) {
        if sketch.arpeggio.iter().all(Option::is_none) {
            return;
        }
        let sample = self.sound(Sound::Kit("pluck", 34));
        for row in 0..ROWS {
            let step = row % STEPS;
            let Some(Tone(tone)) = sketch.arpeggio[step % sketch.arpeggio.len()] else {
                continue;
            };
            let semitone = voicing(&sketch.bars[row / STEPS])[tone];
            let volume = match step % 4 {
                0 => 34,
                2 => 26,
                _ => 20,
            };
            self.note(row, ARPEGGIO, semitone, sample);
            self.effect(row, ARPEGGIO, VOLUME, volume);
            let late = row + ECHO_DELAY;
            if late < ROWS {
                self.note(late, ARPEGGIO_ECHO, semitone, sample);
                self.effect(late, ARPEGGIO_ECHO, VOLUME, volume / 3);
            }
        }
    }

    /// Swells in on the first chord and glides to the others without a new attack.
    fn strings(&mut self, sketch: &Sketch) {
        let sample = self.sound(Sound::Kit("strings", 20));
        for (index, bar) in sketch.bars.iter().enumerate() {
            let row = index * STEPS;
            for (channel, semitone) in STRINGS.into_iter().zip(voicing(bar)) {
                if index == 0 {
                    self.note(row, channel, semitone, sample);
                    self.effect(row, channel, VOLUME, 4);
                    for later in row + 1..row + 4 {
                        self.effect(later, channel, SLIDE_VOLUME, 0x10);
                    }
                } else {
                    self.note(row, channel, semitone, 0);
                    self.effect(row, channel, SLIDE_TO_NOTE, 0x0C);
                    self.effect(row + 1, channel, SLIDE_TO_NOTE, 0);
                }
            }
        }
    }

    fn melody(&mut self, sketch: &Sketch) {
        let mut notes = Vec::new();
        for (index, bar) in sketch.bars.iter().enumerate() {
            for note in &bar.melody {
                notes.push(Held {
                    row: index * STEPS + note.step.0,
                    semitone: note.note.0,
                    length: note.length,
                });
            }
        }
        if notes.is_empty() {
            return;
        }
        let sound = sketch.lead.sound();
        let sample = self.sound(sound);
        let (Sound::Kit(_, volume) | Sound::Wave(_, _, volume)) = sound;
        let echo = notes
            .iter()
            .map(|note| Held {
                row: note.row + ECHO_DELAY,
                ..*note
            })
            .filter(|note| note.row < ROWS)
            .collect();
        self.voice(LEAD, notes, sample, None);
        self.voice(LEAD_ECHO, echo, sample, Some(volume / 3));
    }

    /// One note at a time: each lasts until its end or the next one. Long looped ones vibrate.
    fn voice(&mut self, channel: usize, mut notes: Vec<Held>, sample: u8, volume: Option<u8>) {
        notes.sort_by_key(|note| note.row);
        notes.dedup_by_key(|note| note.row);
        let vibrates = channel != BASS && self.sounds[usize::from(sample) - 1].loop_len > 0;
        for (index, note) in notes.iter().enumerate() {
            let next = notes.get(index + 1).map_or(ROWS, |next| next.row);
            let end = note.row.saturating_add(note.length.max(1)).min(next);
            self.note(note.row, channel, note.semitone, sample);
            if let Some(volume) = volume {
                self.effect(note.row, channel, VOLUME, volume);
            }
            if vibrates {
                for row in note.row + 3..end {
                    self.effect(row, channel, VIBRATO, 0x52);
                }
            }
            if end < next {
                self.effect(end, channel, VOLUME, 0);
            }
        }
    }
}

/// Four tones from low to high within about an octave; the first three carry the chord.
fn voicing(bar: &Bar) -> [usize; 4] {
    let place = |interval: &usize| {
        let class = (bar.root.0 + interval) % 12;
        if class < CHORD_FLOOR {
            class + 12
        } else {
            class
        }
    };
    let mut tones: Vec<usize> = bar.quality.intervals().iter().map(place).collect();
    tones.sort_unstable();
    let top = tones.get(3).copied().unwrap_or(tones[0] + 12);
    [tones[0], tones[1], tones[2], top]
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const SKETCH: &str = r#"{
        "tempo": 118,
        "bars": [
            {"root": "A", "quality": "minor", "melody": [
                {"step": 0, "note": "A-2", "length": 2}, {"step": 4, "note": "E-3", "length": 40}]},
            {"root": "F", "quality": "major", "melody": []},
            {"root": "C", "quality": "major7", "melody": [
                {"step": 8, "note": "G-2", "length": 4}]},
            {"root": "G", "quality": "major", "melody": [
                {"step": 14, "note": "B-3", "length": 99}]}
        ],
        "lead": "square",
        "arpeggio": [0, 2, null, 3],
        "bass": [{"step": 0, "tone": "root", "length": 2}, {"step": 14, "tone": "octave", "length": 9}],
        "strings": true,
        "kick": [0, 8], "snare": [4, 12], "clap": [], "closed_hat": [0, 2], "open_hat": [2],
        "crash": true, "fill": true
    }"#;

    fn arranged() -> Option<Arrangement> {
        let sketch: Sketch = serde_json::from_str(SKETCH).ok()?;
        Some(arrange(&sketch, true))
    }

    fn semitone(cell: Cell) -> Option<usize> {
        (0..36).find(|&s| Note::new(s).is_some_and(|note| note.period() == cell.period))
    }

    #[test]
    fn chords_stay_close_and_the_bass_follows_the_roots() {
        let pattern = arranged().map(|made| made.pattern);
        let at = |row, channel| {
            pattern
                .as_ref()
                .and_then(|p| semitone(p.cell(row, channel)))
        };
        let chord = |row| STRINGS.map(|channel| at(row, channel));
        assert_eq!(chord(0), [Some(9), Some(12), Some(16)]);
        assert_eq!(chord(16), [Some(9), Some(12), Some(17)]);
        assert_eq!(chord(48), [Some(7), Some(11), Some(14)]);
        assert_eq!(
            [at(0, BASS), at(14, BASS), at(16, BASS)],
            [Some(9), Some(21), Some(5)]
        );
    }

    #[test]
    fn notes_end_where_told_and_are_echoed() {
        let pattern = arranged().map(|made| made.pattern);
        let at = |row, channel| pattern.as_ref().map(|p| p.cell(row, channel));
        let silence = Cell {
            effect: VOLUME,
            ..Cell::default()
        };
        assert_eq!(at(2, LEAD), Some(silence));
        assert_eq!(at(5, LEAD_ECHO), Some(silence));
        assert_eq!(at(3, LEAD_ECHO).and_then(semitone), Some(21));
        // Held until the next note at row 40, vibrating.
        assert_eq!(at(39, LEAD).map(|cell| cell.effect), Some(VIBRATO));
        assert_eq!(
            at(0, ARPEGGIO_ECHO).map(|c| (c.effect, c.param)),
            Some((TEMPO, 118))
        );
    }

    #[test]
    fn every_cell_points_to_a_sound() {
        let made = arranged();
        assert!(made.is_some_and(|made| {
            made.sounds.iter().all(|sound| !sound.data.is_empty())
                && made
                    .pattern
                    .rows()
                    .flatten()
                    .all(|cell| usize::from(cell.sample) <= made.sounds.len())
        }));
    }

    #[test]
    fn nonsense_is_refused() {
        for (good, bad) in [
            ("118", "8"),
            ("\"A-2\"", "\"H-2\""),
            ("[0, 8]", "[0, 16]"),
            ("[0, 2, null, 3]", "[4]"),
            ("\"root\": \"F\"", "\"root\": \"Fb\""),
        ] {
            let sketch = SKETCH.replacen(good, bad, 1);
            assert_ne!(sketch, SKETCH);
            assert!(serde_json::from_str::<Sketch>(&sketch).is_err(), "{bad}");
        }
    }
}
