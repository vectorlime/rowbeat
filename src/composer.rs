//! Asks Claude Code, installed on this computer, for a sketch of a pattern or the settings of a
//! sound.

use std::io::{self, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde::Deserialize;
use serde_json::{Value, json};
use thiserror::Error;

use crate::arrange::STEPS;
use crate::module::{Kind, MAX_ROWS, Module, Note};
use crate::synth::{Setting, Synth, Wave};

const PROGRAM: &str = "claude";
const MODEL: &str = "opus";

const INSTRUCTIONS: &str = "\
You compose tracker music. From the listener's description, sketch one pattern: four bars of 4/4, \
16 steps (sixteenth notes) each. A program arranges the sketch: it voices the chords, adds echo, \
vibrato, accents and stereo.

- tempo: beats per minute.
- bars: the chord of each bar and the melody over it. Notes run from C-2 to B-3 (C-2 is middle C). \
Shape a singable phrase with a motif that returns and changes, mostly chord tones on strong beats, \
small steps between, a few leaps and some rests. length is in steps. An empty melody suits intros \
and breaks.
- lead: the sound of the melody.
- arpeggio: up to 16 chord tones, 0 is the lowest and 3 the highest, null is a rest; one per step, \
repeated. Empty for none.
- bass: one bar of rhythm, repeated on every chord. Lock it with the kick. Empty for none.
- kick, snare, clap, closed_hat, open_hat: the steps of one bar where they sound, repeated in \
every bar. Beats are steps 0, 4, 8, 12. Empty for none.
- strings: a soft held chord. crash: a cymbal on the first beat. fill: a drum roll at the end.

Follow the description over your habits: choose the key, the chords, the groove and the density \
that this style really has, and leave parts out when it is sparse. When notes of the song are \
given, write a pattern that belongs to the same song and can follow them: the same key and \
tempo, related motifs.";

const SOUND_INSTRUCTIONS: &str = "\
You design sounds for a tracker. From the listener's description, set a simple synthesizer: one \
wave mixed with noise, a pitch that may fall from above at the start, and a volume that rises, \
falls and may hold. It plays at about 8 kHz in 8 bits, like an old computer.

- name: a short name of the sound in Latin letters.
- wave: the tone. Sine is pure and round, triangle soft, saw bright and buzzing, square hollow.
- pitch: semitones from middle C, where the note C-2 sounds. Drums sit low: a kick near -24.
- bend: semitones the pitch starts above it, falling by about two thirds in bend_ms. Kicks and \
toms fall fast from far above; 0 for none.
- noise: percent of noise in the mix. Snares about 60, hats and cymbals 100, tones 0.
- attack_ms: the rise of the volume. decay_ms: its fall to the held part, or to silence.
- hold: percent of the volume kept while the note is held. 0 plays once, as drums and plucked \
strings do; basses, leads, organs and pads hold.

Instruments the synthesizer cannot really make, such as a piano or a voice, get the nearest \
simple sound.";

/// What Claude Code is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    /// A sketch of a pattern, for `arrange`.
    Pattern,
    /// A `Design`.
    Sound,
}

impl Job {
    fn instructions(self) -> &'static str {
        match self {
            Self::Pattern => INSTRUCTIONS,
            Self::Sound => SOUND_INSTRUCTIONS,
        }
    }

    fn schema(self) -> Value {
        match self {
            Self::Pattern => schema(),
            Self::Sound => sound_schema(),
        }
    }
}

/// A sound as Claude Code designed it.
#[derive(Debug, Deserialize)]
pub struct Design {
    pub name: String,
    #[serde(flatten)]
    pub synth: Synth,
}

#[derive(Debug, Error)]
pub enum ComposerError {
    #[error("Claude Code is not installed")]
    Missing,
    #[error("Claude Code does not run: {0}")]
    Broken(#[from] io::Error),
    #[error("Claude Code refused: {0}")]
    Refused(String),
    #[error("Claude Code gave an unusable answer: {0}")]
    Nonsense(#[from] serde_json::Error),
}

/// Access to Claude other than the login of Claude Code. Has no `Debug`, so it cannot be logged.
///
/// Tokens of subscriptions are refused: Anthropic lets only its own programs keep them.
pub struct ApiKey(String);

impl ApiKey {
    /// Terminals break long keys into lines, so spaces are skipped.
    pub fn parse(text: &str) -> Option<Self> {
        let secret: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let valid =
            secret.starts_with("sk-ant-api") && secret.chars().all(|c| c.is_ascii_graphic());
        valid.then_some(Self(secret))
    }

    pub fn secret(&self) -> &str {
        &self.0
    }

    /// Enough to tell one key from another.
    pub fn ending(&self) -> &str {
        &self.0[self.0.len() - 4..]
    }

    /// Other ways to log in must not win over the key.
    fn give_to(&self, command: &mut Command) {
        command
            .env_remove("ANTHROPIC_AUTH_TOKEN")
            .env_remove("CLAUDE_CODE_OAUTH_TOKEN")
            .env("ANTHROPIC_API_KEY", &self.0)
            // Without it a key may be silently ignored in favour of the login.
            .arg("--bare");
    }
}

/// A running request. Dropping it stops the program.
pub struct Request {
    child: Child,
}

/// The two ends of the conversation, to be used away from the window's thread.
pub struct Pipes {
    question: String,
    stdin: ChildStdin,
    stdout: ChildStdout,
}

impl Request {
    /// Without a key Claude Code uses its own login.
    pub fn start(
        job: Job,
        question: String,
        key: Option<&ApiKey>,
    ) -> Result<(Self, Pipes), ComposerError> {
        let mut command = Command::new(PROGRAM);
        command
            .args(["--print", "--safe-mode", "--strict-mcp-config"])
            .args(["--no-session-persistence", "--tools", ""])
            .args(["--model", MODEL, "--effort", "medium"])
            .args(["--system-prompt", job.instructions()])
            .args(["--output-format", "json"])
            .args(["--json-schema", &job.schema().to_string()])
            .current_dir(std::env::temp_dir())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        if let Some(key) = key {
            key.give_to(&mut command);
        }
        let mut child = command.spawn().map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => ComposerError::Missing,
            _ => ComposerError::Broken(error),
        })?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        let request = Self { child };
        let (stdin, stdout) = pipes.ok_or_else(|| io::Error::from(io::ErrorKind::BrokenPipe))?;
        let pipes = Pipes {
            question,
            stdin,
            stdout,
        };
        Ok((request, pipes))
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        // Also collects a program that has already finished.
        if let Err(error) = self.child.kill().and_then(|()| self.child.wait()) {
            log::warn!("cannot stop {PROGRAM}: {error}");
        }
    }
}

impl Pipes {
    /// Blocks until the program answers or is stopped. The answer follows the schema of the job.
    pub fn talk<T: serde::de::DeserializeOwned>(self) -> Result<T, ComposerError> {
        let Self {
            question,
            mut stdin,
            mut stdout,
        } = self;
        stdin.write_all(question.as_bytes())?;
        drop(stdin);
        let mut answer = String::new();
        stdout.read_to_string(&mut answer)?;
        read_answer(&answer)
    }
}

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    is_error: bool,
    #[serde(default)]
    result: String,
    structured_output: Option<Value>,
}

fn read_answer<T: serde::de::DeserializeOwned>(answer: &str) -> Result<T, ComposerError> {
    let answer: Answer = serde_json::from_str(answer)?;
    match answer.structured_output {
        Some(output) if !answer.is_error => Ok(serde_json::from_value(output)?),
        _ => Err(ComposerError::Refused(answer.result)),
    }
}

/// The wish together with the notes it has to fit: the nearest pattern up to `order`.
pub fn question(wish: &str, module: &Module, order: usize) -> String {
    let mut text = format!("Description: {wish}\n");
    let last = order.min(module.orders.len() - 1);
    let Some(near) = (0..=last)
        .rev()
        .find(|&order| !module.pattern_at(order).is_empty())
    else {
        return text;
    };
    let tempo = module.tempo_at(near, MAX_ROWS);
    let bpm = u32::from(tempo.bpm) * 6 / u32::from(tempo.speed.max(1));
    text += &format!("\nThe song so far, {bpm} BPM. Its last pattern, as step:note by channel:\n");
    let pattern = module.pattern_at(near);
    for channel in 0..module.channels() {
        let mut sound = 0;
        let mut line = String::new();
        for (row, cells) in pattern.rows().enumerate() {
            let cell = cells[channel];
            if cell.sample > 0 {
                sound = cell.sample;
            }
            if let Some(note) = cell.converted(module.kind, Kind::Mod).note_name() {
                line += &format!(" {row}:{note}");
            }
        }
        if !line.is_empty() {
            let name = module.sound_name(sound).unwrap_or_default();
            text += &format!("{name:?}:{line}\n");
        }
    }
    text
}

fn object(properties: Value) -> Value {
    let required: Vec<String> = properties
        .as_object()
        .map(|all| all.keys().cloned().collect())
        .unwrap_or_default();
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

fn sound_schema() -> Value {
    let waves: Vec<&str> = Wave::ALL.into_iter().map(Wave::key).collect();
    let mut properties = json!({
        "name": {"type": "string", "minLength": 1, "maxLength": 20},
        "wave": {"type": "string", "enum": waves},
    });
    if let Some(all) = properties.as_object_mut() {
        for setting in Setting::ALL {
            let range = setting.range();
            all.insert(
                setting.key().to_owned(),
                json!({"type": "integer", "minimum": range.start(), "maximum": range.end()}),
            );
        }
    }
    object(properties)
}

fn schema() -> Value {
    let names: Vec<String> = Note::names().collect();
    let roots: Vec<&str> = names[..12]
        .iter()
        .map(|name| name.trim_end_matches(['-', '1']))
        .collect();
    let step = json!({"type": "integer", "minimum": 0, "maximum": STEPS - 1});
    let steps = json!({"type": "array", "items": step, "maxItems": STEPS});
    let length = |max: usize| json!({"type": "integer", "minimum": 1, "maximum": max});
    let melody_note = object(json!({
        "step": step,
        "note": {"type": "string", "enum": names[12..]},
        "length": length(4 * STEPS),
    }));
    let bar = object(json!({
        "root": {"type": "string", "enum": roots},
        "quality": {"type": "string", "enum": [
            "major", "minor", "sus2", "sus4", "diminished", "major7", "minor7", "dominant7"
        ]},
        "melody": {"type": "array", "items": melody_note, "maxItems": STEPS},
    }));
    let bass_note = object(json!({
        "step": step,
        "tone": {"type": "string", "enum": ["root", "fifth", "octave"]},
        "length": length(STEPS),
    }));
    object(json!({
        "tempo": {"type": "integer", "minimum": 50, "maximum": 220},
        "bars": {"type": "array", "items": bar, "minItems": 4, "maxItems": 4},
        "lead": {"type": "string", "enum": [
            "square", "saw", "triangle", "organ", "bell", "pluck"
        ]},
        "arpeggio": {"type": "array", "maxItems": STEPS, "items": {"anyOf": [
            {"type": "integer", "minimum": 0, "maximum": 3}, {"type": "null"}
        ]}},
        "bass": {"type": "array", "items": bass_note, "maxItems": STEPS},
        "strings": {"type": "boolean"},
        "kick": steps,
        "snare": steps,
        "clap": steps,
        "closed_hat": steps,
        "open_hat": steps,
        "crash": {"type": "boolean"},
        "fill": {"type": "boolean"},
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::arrange::{Sketch, tests::SKETCH};

    #[test]
    fn answers_are_read_and_refusals_explained() {
        let good = format!(r#"{{"is_error": false, "result": "", "structured_output": {SKETCH}}}"#);
        assert!(read_answer::<Sketch>(&good).is_ok());
        let refusal = r#"{"is_error": true, "result": "Please run /login"}"#;
        assert!(matches!(
            read_answer::<Sketch>(refusal),
            Err(ComposerError::Refused(reason)) if reason == "Please run /login"
        ));
        assert!(matches!(
            read_answer::<Sketch>(""),
            Err(ComposerError::Nonsense(_))
        ));
    }

    #[test]
    fn a_designed_sound_has_every_setting_of_the_schema() {
        let answer = r#"{"is_error": false, "result": "", "structured_output": {
            "name": "thump", "wave": "sine", "pitch": -24, "bend": 20, "bend_ms": 30,
            "noise": 0, "attack_ms": 0, "decay_ms": 300, "hold": 0}}"#;
        let design = read_answer::<Design>(answer);
        assert!(
            design
                .as_ref()
                .is_ok_and(|d| d.name == "thump" && d.synth.pitch == -24)
        );
        let schema = sound_schema();
        let required = schema["required"].as_array().map(Vec::len);
        assert_eq!(required, Some(Setting::ALL.len() + 2));
        assert_eq!(schema["properties"]["wave"]["enum"][2], "saw");
    }

    #[test]
    fn only_api_keys_are_taken() {
        let key = ApiKey::parse(" sk-ant-api03-ab\n  cd\n");
        assert_eq!(key.as_ref().map(ApiKey::secret), Some("sk-ant-api03-abcd"));
        assert_eq!(key.as_ref().map(ApiKey::ending), Some("abcd"));
        for other in ["sk-ant-oat01-abcd", "sk-proj-abcd", "sk-ant-api03-ключ"] {
            assert!(ApiKey::parse(other).is_none());
        }
    }

    #[test]
    fn the_question_carries_the_notes_before() {
        let mut module = Module::new(4);
        assert!(!question("calm", &module, 0).contains("BPM"));
        module.samples[0].name = "flute".to_owned();
        let cell = Arc::make_mut(&mut module.patterns[0]).cell_mut(5, 2);
        (cell.period, cell.sample) = (428, 1);
        let tempo = Arc::make_mut(&mut module.patterns[0]).cell_mut(0, 0);
        (tempo.effect, tempo.param) = (0xF, 98);
        let question = question("calm", &module, 0);
        assert!(question.contains("98 BPM") && question.contains("\"flute\": 5:C-2"));
    }
}
