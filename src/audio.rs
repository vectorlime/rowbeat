//! The sound output: owns the device stream and talks to the replayer inside it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig};
use thiserror::Error;

use crate::module::Module;
use crate::player::{Command, Player, Position};

/// Commands wait here at most for one audio buffer.
const QUEUE: usize = 256;

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("no output device")]
    NoDevice,
    #[error("the device wants {0} samples")]
    Format(SampleFormat),
    #[error(transparent)]
    Device(#[from] cpal::Error),
    #[error("the audio thread does not respond")]
    Stuck,
}

pub struct Audio {
    stream: Stream,
    commands: SyncSender<Command>,
    position: Arc<AtomicU64>,
    failures: Receiver<cpal::Error>,
    /// Modules the audio thread may still use. Kept here so that they are freed on this thread:
    /// releasing memory inside the audio callback could make the sound stutter.
    lent: Vec<Arc<Module>>,
}

impl Audio {
    pub fn open(module: &Arc<Module>) -> Result<Self, AudioError> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or(AudioError::NoDevice)?;
        let supported = device.default_output_config()?;
        let format = supported.sample_format();
        let config: StreamConfig = supported.into();
        let player = Player::new(Arc::clone(module), config.sample_rate);

        let (commands, inbox) = sync_channel(QUEUE);
        let (report, failures) = sync_channel(QUEUE);
        let position = Arc::new(AtomicU64::new(0));
        let link = Link {
            player,
            inbox,
            report,
            position: Arc::clone(&position),
        };
        let stream = match format {
            SampleFormat::F32 => link.connect::<f32>(&device, config),
            SampleFormat::I16 => link.connect::<i16>(&device, config),
            SampleFormat::I32 => link.connect::<i32>(&device, config),
            SampleFormat::U16 => link.connect::<u16>(&device, config),
            other => return Err(AudioError::Format(other)),
        }?;
        let audio = Self {
            stream,
            commands,
            position,
            failures,
            lent: vec![Arc::clone(module)],
        };
        audio.stream.play()?;
        Ok(audio)
    }

    pub fn send(&mut self, command: Command) -> Result<(), AudioError> {
        self.lent.retain(|module| Arc::strong_count(module) > 1);
        if let Command::SetModule(module) | Command::Preview { module, .. } = &command {
            self.lent.push(Arc::clone(module));
        }
        self.commands
            .try_send(command)
            .map_err(|_| AudioError::Stuck)
    }

    pub fn position(&self) -> Position {
        unpack(self.position.load(Ordering::Relaxed))
    }

    /// An error after which the stream is dead and has to be opened again.
    pub fn failure(&self) -> Option<cpal::Error> {
        self.failures.try_iter().find(|error| {
            !matches!(
                error.kind(),
                ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied
            )
        })
    }
}

/// Everything that moves into the audio thread.
struct Link {
    player: Player,
    inbox: Receiver<Command>,
    report: SyncSender<cpal::Error>,
    position: Arc<AtomicU64>,
}

impl Link {
    fn connect<T>(self, device: &Device, config: StreamConfig) -> Result<Stream, cpal::Error>
    where
        T: SizedSample + FromSample<f32>,
    {
        let Self {
            mut player,
            inbox,
            report,
            position,
        } = self;
        let channels = usize::from(config.channels);
        device.build_output_stream(
            config,
            move |data: &mut [T], _| {
                for command in inbox.try_iter() {
                    player.handle(command);
                }
                for frame in data.chunks_exact_mut(channels) {
                    write_frame(frame, player.frame());
                }
                position.store(pack(player.position()), Ordering::Relaxed);
            },
            move |error| {
                // A full queue already holds an error the window has not looked at yet.
                drop(report.try_send(error));
            },
            None,
        )
    }
}

fn write_frame<T: SizedSample + FromSample<f32>>(frame: &mut [T], [left, right]: [f32; 2]) {
    if let [mono] = frame {
        *mono = T::from_sample(f32::midpoint(left, right));
        return;
    }
    frame.fill(T::EQUILIBRIUM);
    for (out, side) in frame.iter_mut().zip([left, right]) {
        *out = T::from_sample(side);
    }
}

fn pack(position: Position) -> u64 {
    u64::from(position.playing) << 16 | (position.order as u64) << 8 | position.row as u64
}

fn unpack(packed: u64) -> Position {
    Position {
        playing: packed >> 16 & 1 == 1,
        order: (packed >> 8 & 0xFF) as usize,
        row: (packed & 0xFF) as usize,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_survives_packing() {
        let position = Position {
            playing: true,
            order: 127,
            row: 63,
        };
        assert_eq!(unpack(pack(position)), position);
    }

    #[test]
    fn sound_reaches_any_number_of_speakers() {
        let mut mono = [0.0f32];
        write_frame(&mut mono, [0.5, 0.25]);
        assert_eq!(mono, [0.375]);
        let mut surround = [9.0f32; 4];
        write_frame(&mut surround, [0.5, 0.25]);
        assert_eq!(surround, [0.5, 0.25, 0.0, 0.0]);
    }
}
