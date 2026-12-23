//! The window: holds the open song, the sound and what is being typed or dragged.

mod compose;
mod generate;
mod grid;
mod icon;
pub mod menu;
mod panels;
mod style;

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Bounds, ClipboardItem, Context, FocusHandle, KeyDownEvent, KeyUpEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathPromptOptions, Pixels, Point, PromptButton,
    PromptLevel, ScrollDelta, ScrollEvent, ScrollHandle, Window, div, point, prelude::*, px,
};

use crate::audio::{Audio, AudioError};
use crate::editor::{Column, Editor, Field, MAX_STEP, octaves};
use crate::file;
use crate::keys;
use crate::kit;
use crate::module::{DEFAULT_CHANNELS, Module, Note};
use crate::player::{Command, Mode};
use crate::project;
use crate::recording;
use crate::settings::{MAX_LISTENING, Settings};
use crate::text::{self, Language, Text, t};
use crate::theme::Theme;
use crate::wave;
use compose::{Access, Composer};
use generate::Generator;
use grid::{Grid, Room, Scroll, Target};
use menu::{
    Copy, Cut, DeleteRow, Export, InsertRow, New, OctaveDown, OctaveUp, Open, Paste, PlayPattern,
    PlaySong, Quit, Redo, Save, SaveAs, SelectPattern, SemitoneDown, SemitoneUp, Stop,
    ToggleRecord, Undo,
};

/// How often the window looks where the song is.
const POLL: Duration = Duration::from_millis(16);
const MIN_CHANNELS: usize = 4;
/// The key that writes the end of a note.
const KEY_OFF: &str = "1";
/// The key that writes silence.
const KEY_CUT: &str = "`";

/// What to do once the open song is saved or given up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum After {
    New,
    Open,
    Quit,
}

/// Another module, or the ready sounds, opened only to take samples from.
struct Donor {
    name: String,
    module: Arc<Module>,
}

struct Typing {
    field: Field,
    text: String,
}

pub struct Rowbeat {
    settings: Settings,
    editor: Editor,
    audio: Option<Audio>,
    /// The song as the audio thread knows it.
    heard: Arc<Module>,
    playing: bool,
    muted: u64,
    recording: bool,
    focus: FocusHandle,
    scroll: Scroll,
    /// The part of a line the wheel has turned so far.
    wheel_rest: Point<f32>,
    selecting: bool,
    typing: Option<Typing>,
    donor: Option<Donor>,
    composer: Option<Composer>,
    generator: Option<Generator>,
    /// How Claude Code is reached, read from the keychain when first needed.
    access: Access,
    wave_len: usize,
    wave_area: Rc<Cell<Bounds<Pixels>>>,
    pen: Option<wave::Point>,
    volume_area: Rc<Cell<Bounds<Pixels>>>,
    /// The volume slider is held with the mouse.
    turning_volume: bool,
    sounding_key: Option<String>,
    message: Option<String>,
    asking: bool,
    title: String,
    orders_scroll: ScrollHandle,
    samples_scroll: ScrollHandle,
}

impl Rowbeat {
    pub fn new(
        path: Option<PathBuf>,
        settings: Settings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        style::set_theme(settings.theme);
        let editor = Editor::new(Module::new(DEFAULT_CHANNELS), None);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut rowbeat = Self {
            settings,
            heard: Arc::clone(editor.module()),
            editor,
            audio: None,
            playing: false,
            muted: 0,
            recording: true,
            focus,
            scroll: Scroll::default(),
            wheel_rest: Point::default(),
            selecting: false,
            typing: None,
            donor: None,
            composer: None,
            generator: None,
            access: Access::default(),
            wave_len: 32,
            wave_area: Rc::default(),
            pen: None,
            volume_area: Rc::default(),
            turning_volume: false,
            sounding_key: None,
            message: None,
            asking: false,
            title: String::new(),
            orders_scroll: ScrollHandle::new(),
            samples_scroll: ScrollHandle::new(),
        };
        if let Some(path) = path {
            rowbeat.load(&path, window, cx);
        }
        rowbeat.follow_playback(window, cx);

        let view = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            view.update(cx, |rowbeat, cx| rowbeat.may_close(window, cx))
                .unwrap_or(true)
        });
        rowbeat
    }

    fn follow_playback(&self, window: &Window, cx: &Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let alive = this.update(cx, |rowbeat, cx| {
                    if rowbeat.look_at_playback() {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Returns whether anything on the screen has to change.
    fn look_at_playback(&mut self) -> bool {
        let Some(audio) = &self.audio else {
            return false;
        };
        if let Some(error) = audio.failure() {
            self.audio = None;
            self.playing = false;
            self.message = Some(text::audio_error(&AudioError::Device(error)));
            return true;
        }
        let position = audio.position();
        let changed = position.playing != self.playing;
        self.playing = position.playing;
        if !position.playing {
            return changed;
        }
        let order = position.order.min(self.editor.module().orders.len() - 1);
        if order == self.editor.order() && position.row == self.editor.cursor.row {
            return changed;
        }
        if order != self.editor.order() {
            self.orders_scroll.scroll_to_item(order);
        }
        self.editor.cursor.row = position.row;
        self.editor.go_to(order);
        true
    }

    // --- Sound ---

    fn send(&mut self, command: Command) {
        if let Err(error) = self.try_send(command) {
            self.audio = None;
            self.playing = false;
            self.message = Some(text::audio_error(&error));
        }
    }

    /// Opens the device on the first sound, or again after it was lost.
    fn try_send(&mut self, command: Command) -> Result<(), AudioError> {
        let module = self.editor.module();
        let audio = match &mut self.audio {
            Some(audio) => audio,
            slot => {
                let mut audio = Audio::open(module)?;
                audio.send(Command::Volume(self.settings.gain()))?;
                audio.send(Command::Mute(self.muted))?;
                self.heard = Arc::clone(module);
                slot.insert(audio)
            }
        };
        if !Arc::ptr_eq(&self.heard, module) {
            self.heard = Arc::clone(module);
            audio.send(Command::SetModule(Arc::clone(module)))?;
        }
        audio.send(command)
    }

    /// Lets a running song hear the edit.
    fn share_edits(&mut self) {
        if self.audio.is_some() && !Arc::ptr_eq(&self.heard, self.editor.module()) {
            self.send(Command::Mute(self.muted));
        }
    }

    fn play(&mut self, mode: Mode, order: usize, row: usize) {
        self.send(Command::Play {
            mode,
            order,
            row,
            tempo: self.editor.module().tempo_at(order, row),
        });
    }

    fn stop(&mut self) {
        if self.audio.is_some() {
            self.send(Command::Stop);
        }
    }

    fn preview(&mut self, module: Arc<Module>, sample: usize, note: Note) {
        if module.samples[sample].data.is_empty() {
            return;
        }
        self.send(Command::Preview {
            module,
            sample,
            note,
        });
    }

    fn listen_to_donor(&mut self, sample: usize) {
        if let (Some(donor), Some(note)) = (
            &self.donor,
            self.donor
                .as_ref()
                .and_then(|donor| Note::from_key(donor.module.kind.middle().into())),
        ) {
            self.preview(Arc::clone(&donor.module), sample, note);
        }
    }

    fn toggle_mute(&mut self, channel: usize, alone: bool) {
        let bit = 1u64 << channel;
        self.muted = if !alone {
            self.muted ^ bit
        } else if self.muted == !bit {
            0
        } else {
            !bit
        };
        if self.audio.is_some() {
            self.send(Command::Mute(self.muted));
        }
    }

    fn turn_volume(&mut self, at: Point<Pixels>) {
        let area = self.volume_area.get();
        let way = f32::from(area.size.width) - panels::KNOB;
        let along = f32::from(at.x - area.origin.x) - panels::KNOB / 2.0;
        let percent = (along / way).clamp(0.0, 1.0) * f32::from(MAX_LISTENING);
        self.settings.volume = percent.round() as u8;
        if self.audio.is_some() {
            self.send(Command::Volume(self.settings.gain()));
        }
    }

    fn volume_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.turning_volume = true;
        self.turn_volume(event.position);
        cx.notify();
    }

    // --- Settings ---

    fn choose_theme(&mut self, theme: Theme) {
        self.settings.theme = theme;
        style::set_theme(theme);
        self.save_settings();
    }

    fn choose_language(&mut self, language: Language, cx: &mut Context<Self>) {
        self.settings.language = Some(language);
        text::set_language(language);
        menu::set_menus(cx);
        self.save_settings();
    }

    fn save_settings(&mut self) {
        if let Err(error) = self.settings.save() {
            self.message = Some(text::settings_failed(&error));
        }
    }

    // --- Files ---

    fn load(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        match file::load(path) {
            Ok(module) => self.start_song(module, Some(path.to_owned())),
            Err(message) => Self::refuse(&message, window, cx),
        }
    }

    /// Says why a file was not opened, so that it cannot be overlooked.
    fn refuse(message: &str, window: &mut Window, cx: &mut Context<Self>) {
        let answer = window.prompt(
            PromptLevel::Critical,
            t(Text::NotOpened),
            Some(message),
            &[PromptButton::ok(t(Text::Understood))],
            cx,
        );
        cx.spawn(async move |_, _| {
            if let Err(error) = answer.await {
                log::debug!("the message was closed with the window: {error}");
            }
        })
        .detach();
    }

    fn start_song(&mut self, module: Module, path: Option<PathBuf>) {
        self.stop();
        self.editor.replace(module, path);
        self.muted = self.editor.module().muted();
        self.scroll = Scroll::default();
        self.donor = None;
        self.composer = None;
        self.generator = None;
        self.share_edits();
        self.orders_scroll.scroll_to_item(0);
        self.samples_scroll.scroll_to_item(0);
    }

    fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.finish_typing();
        if self.editor.is_dirty() {
            self.leave(After::Quit, window, cx);
            return false;
        }
        true
    }

    fn leave(&mut self, after: After, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_typing();
        if !self.editor.is_dirty() {
            self.proceed(after, window, cx);
            return;
        }
        if self.asking {
            return;
        }
        self.asking = true;
        let answer = window.prompt(
            PromptLevel::Warning,
            t(Text::UnsavedTitle),
            Some(t(Text::UnsavedDetail)),
            &[
                PromptButton::ok(t(Text::Save)),
                PromptButton::new(t(Text::Discard)),
                PromptButton::cancel(t(Text::Cancel)),
            ],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let choice = answer.await;
            this.update_in(cx, |rowbeat, window, cx| {
                rowbeat.asking = false;
                match choice {
                    Ok(0) => rowbeat.save(false, Some(after), window, cx),
                    Ok(1) => rowbeat.proceed(after, window, cx),
                    _ => {}
                }
            })
        })
        .detach_and_log_err(cx);
    }

    fn proceed(&mut self, after: After, window: &mut Window, cx: &mut Context<Self>) {
        match after {
            After::New => self.start_song(Module::new(DEFAULT_CHANNELS), None),
            After::Open => self.choose_file(window, cx, |rowbeat, path, window, cx| {
                rowbeat.load(&path, window, cx);
            }),
            After::Quit => cx.quit(),
        }
        cx.notify();
    }

    fn choose_file(
        &self,
        window: &Window,
        cx: &Context<Self>,
        done: impl FnOnce(&mut Self, PathBuf, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let choice = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let chosen = choice.await?;
            this.update_in(cx, |rowbeat, window, cx| {
                match chosen {
                    Ok(Some(paths)) => {
                        if let Some(path) = paths.into_iter().next() {
                            done(rowbeat, path, window, cx);
                        }
                    }
                    Ok(None) => {}
                    Err(error) => rowbeat.message = Some(text::dialog_failed(&error)),
                }
                cx.notify();
            })
        })
        .detach_and_log_err(cx);
    }

    /// Songs of other trackers are exported, so saving one asks for a new name.
    fn save(
        &mut self,
        elsewhere: bool,
        after: Option<After>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_typing();
        let path = self.editor.path.clone();
        if let Some(path) = path.filter(|path| !elsewhere && file::is_project(path)) {
            self.save_to(path, after, window, cx);
            return;
        }
        self.ask_new_path(
            project::EXTENSION,
            window,
            cx,
            move |rowbeat, path, window, cx| {
                rowbeat.save_to(path, after, window, cx);
            },
        );
    }

    /// Writes the song for other trackers; the open file stays what it was.
    fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_typing();
        let extension = file::extension(self.editor.module().kind);
        self.ask_new_path(extension, window, cx, |rowbeat, path, _, cx| {
            rowbeat.message = Some(match file::export(rowbeat.editor.module(), &path) {
                Ok(()) => text::exported(&path),
                Err(message) => message,
            });
            cx.notify();
        });
    }

    /// Offers the song's name with `extension`, in the folder of its file.
    fn ask_new_path(
        &self,
        extension: &str,
        window: &Window,
        cx: &Context<Self>,
        done: impl FnOnce(&mut Self, PathBuf, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let known = self.editor.path.as_deref();
        let folder = known
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(std::env::home_dir)
            .unwrap_or_default();
        let name = known
            .and_then(Path::file_stem)
            .map_or_else(|| "song".into(), |name| name.to_string_lossy());
        let name = format!("{name}.{extension}");
        let choice = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let chosen = choice.await?;
            this.update_in(cx, |rowbeat, window, cx| match chosen {
                Ok(Some(path)) => done(rowbeat, path, window, cx),
                Ok(None) => {}
                Err(error) => {
                    rowbeat.message = Some(text::dialog_failed(&error));
                    cx.notify();
                }
            })
        })
        .detach_and_log_err(cx);
    }

    fn save_to(
        &mut self,
        path: PathBuf,
        after: Option<After>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match file::save(self.editor.module(), &path) {
            Ok(()) => {
                self.editor.mark_saved(path);
                if let Some(after) = after {
                    self.proceed(after, window, cx);
                }
            }
            Err(message) => self.message = Some(message),
        }
        cx.notify();
    }

    fn open_kit(&mut self) {
        self.donor = Some(Donor {
            name: t(Text::KitTitle).to_owned(),
            module: Arc::new(kit::module()),
        });
    }

    /// A sound file goes into the chosen slot at once; a song shows its samples to take from.
    fn open_donor(&mut self, window: &Window, cx: &Context<Self>) {
        self.choose_file(window, cx, |rowbeat, path, window, cx| {
            if recording::is_recording(&path) {
                match file::import(&path) {
                    Ok(recording) => rowbeat.take_recording(&recording, &path),
                    Err(message) => Self::refuse(&message, window, cx),
                }
                return;
            }
            match file::load(&path) {
                Ok(module) => {
                    rowbeat.donor = Some(Donor {
                        name: path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        module: Arc::new(module),
                    });
                }
                Err(message) => Self::refuse(&message, window, cx),
            }
        });
    }

    /// Named after its file, as far as the format can write the name.
    fn take_recording(&mut self, recording: &recording::Recording, path: &Path) {
        let kind = self.editor.module().kind;
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let name: String = stem
            .chars()
            .filter(|&c| Field::SampleName.accepts(c, kind))
            .take(Field::SampleName.max_len(kind))
            .collect();
        self.editor
            .take_sample(&recording.sample(name.trim()), recording::Recording::FORMAT);
        self.share_edits();
        if recording.cut {
            self.message = Some(text::recording_cut(recording.seconds()));
        }
    }

    // --- Typing into fields ---

    fn start_typing(&mut self, field: Field) {
        self.finish_typing();
        self.typing = Some(Typing {
            field,
            text: self.editor.field(field),
        });
    }

    fn finish_typing(&mut self) {
        self.stop_describing();
        self.stop_wishing();
        if let Some(Typing { field, text }) = self.typing.take() {
            self.editor.set_field(field, &text);
            self.share_edits();
        }
    }

    fn type_into_field(&mut self, event: &KeyDownEvent) {
        let key = &event.keystroke;
        match key.key.as_str() {
            "enter" | "tab" => self.finish_typing(),
            "escape" => self.typing = None,
            name => {
                let Some(Typing { text, .. }) = &mut self.typing else {
                    return;
                };
                if name == "backspace" {
                    text.pop();
                    return;
                }
                if let Some(typed) = &key.key_char {
                    self.insert_into_field(typed);
                }
            }
        }
    }

    fn insert_into_field(&mut self, added: &str) {
        let Some(Typing { field, text }) = &mut self.typing else {
            return;
        };
        let kind = self.editor.module().kind;
        for typed in added.chars() {
            if !field.accepts(typed, kind) {
                if typed.is_alphabetic() && !typed.is_ascii() {
                    self.message = Some(t(Text::LatinOnly).to_owned());
                }
            } else if text.chars().count() < field.max_len(kind) {
                text.push(typed);
            }
        }
    }

    /// Takes the whole text being typed, or the selected cells when nothing is typed.
    fn copy(&mut self, cut: bool, cx: &mut Context<Self>) {
        self.message = None;
        if let Some(Typing { text, .. }) = &mut self.typing {
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
            if cut {
                text.clear();
            }
        } else if self.is_describing() {
            self.copy_description(cut, cx);
        } else if self.is_wishing() {
            self.copy_wish(cut, cx);
        } else if cut {
            self.editor.cut();
            self.share_edits();
        } else {
            self.editor.copy();
        }
        cx.notify();
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        self.message = None;
        if self.typing.is_some() {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                self.insert_into_field(&text);
            }
        } else if self.is_describing() {
            self.paste_description(cx);
        } else if self.is_wishing() {
            self.paste_wish(cx);
        } else {
            self.editor.paste();
            self.share_edits();
        }
        cx.notify();
    }

    // --- Keyboard ---

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.platform || modifiers.control {
            return;
        }
        self.message = None;
        if self.typing.is_some() {
            self.type_into_field(event);
        } else if self.is_describing() {
            self.type_description(event, cx);
        } else if self.is_wishing() {
            self.type_wish(event, cx);
        } else {
            self.tracker_key(event);
            self.share_edits();
            self.reveal_cursor(window);
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn tracker_key(&mut self, event: &KeyDownEvent) {
        let extend = event.keystroke.modifiers.shift;
        let key = event.keystroke.key.as_str();
        let editor = &mut self.editor;
        match key {
            "up" | "down" | "pageup" | "pagedown" | "home" | "end" => {
                editor.select(extend);
                editor.move_rows(match key {
                    "up" => -1,
                    "down" => 1,
                    "pageup" => -16,
                    "pagedown" => 16,
                    "home" => isize::MIN,
                    _ => isize::MAX,
                });
            }
            "left" | "right" => {
                let by = if key == "left" { -1 } else { 1 };
                editor.select(extend);
                // A selection is made of whole cells.
                if extend {
                    editor.move_channels(by);
                } else {
                    editor.move_columns(by);
                }
            }
            "tab" => {
                editor.select(false);
                editor.move_channels(if extend { -1 } else { 1 });
                editor.cursor.column = Column::Note;
            }
            "escape" => {
                editor.select(false);
                self.donor = None;
                self.composer = None;
                self.generator = None;
            }
            "[" => self.change_octave(-1),
            "]" => self.change_octave(1),
            "space" if !event.is_held => {
                if self.playing {
                    self.stop();
                } else {
                    self.play(Mode::Song, self.editor.order(), self.editor.cursor.row);
                }
            }
            "enter" if !event.is_held => self.play(Mode::Pattern, self.editor.order(), 0),
            "backspace" | "delete" if self.recording => editor.clear(),
            _ if editor.cursor.column == Column::Note => {
                if key == KEY_OFF || key == KEY_CUT {
                    if self.recording {
                        editor.select(false);
                        if key == KEY_OFF {
                            editor.put_key_off();
                        } else {
                            editor.put_key_cut();
                        }
                    }
                } else if !event.is_held {
                    self.piano_key(key);
                }
            }
            _ => {
                if self.recording
                    && let Some(symbol) = keys::symbol(key)
                {
                    editor.select(false);
                    editor.put_symbol(symbol);
                }
            }
        }
    }

    fn piano_key(&mut self, key: &str) {
        let Some(note) = keys::piano(key).and_then(|key| self.editor.note(key)) else {
            return;
        };
        if self.recording {
            self.editor.select(false);
            self.editor.put_note(note);
        }
        let module = Arc::clone(self.editor.module());
        self.preview(module, self.editor.sound().sample, note);
        self.sounding_key = Some(key.to_owned());
    }

    /// Looped samples sound while the key is held, others play to their end.
    fn key_up(&mut self, event: &KeyUpEvent, _: &mut Window, _: &mut Context<Self>) {
        if self.sounding_key.as_ref() == Some(&event.keystroke.key) {
            self.sounding_key = None;
            if self.editor.current_sample().loop_len > 0 {
                self.send(Command::StopPreview);
            }
        }
    }

    fn change_octave(&mut self, by: isize) {
        let range = octaves(self.editor.module().kind);
        let octave = self.editor.octave.saturating_add_signed(by);
        self.editor.octave = octave.clamp(*range.start(), *range.end());
    }

    fn change_step(&mut self, by: isize) {
        self.editor.step = self.editor.step.saturating_add_signed(by).min(MAX_STEP);
    }

    /// The editor makes even numbers of channels; files with others open as they are.
    fn change_channels(&mut self, more: bool) {
        let now = self.editor.module().channels();
        let next = if more {
            (now / 2 + 1) * 2
        } else {
            now.div_ceil(2).saturating_sub(1) * 2
        };
        self.editor
            .set_channels(next.clamp(MIN_CHANNELS, self.editor.module().kind.max_channels()));
        self.share_edits();
    }

    fn transpose(&mut self, semitones: i32) {
        if !self.editor.transpose(semitones) {
            self.message = Some(t(Text::OutOfOctaves).to_owned());
        }
    }

    // --- Mouse ---

    fn room(&self, window: &Window) -> Room {
        let size = window.viewport_size();
        Room::within(
            f32::from(size.width) - style::LEFT - style::RIGHT,
            f32::from(size.height) - style::TOP - style::BOTTOM,
            self.editor.module().kind,
            self.editor.rows(),
        )
    }

    fn reveal_cursor(&mut self, window: &Window) {
        self.scroll = self.scroll.reveal(self.editor.cursor, self.room(window));
    }

    /// Keeps the playing row in the middle and the scroll valid after any edit or resize.
    fn settle_scroll(&mut self, window: &Window) {
        let room = self.room(window);
        if self.playing {
            self.scroll = self.scroll.centre(self.editor.cursor.row, room);
        }
        self.scroll = self.clamped(self.scroll, room);
    }

    fn clamped(&self, scroll: Scroll, room: Room) -> Scroll {
        scroll.clamp(room, self.editor.rows(), self.editor.module().channels())
    }

    fn target(&self, at: Point<Pixels>) -> Option<Target> {
        let corner = point(px(style::LEFT), px(style::TOP));
        grid::target(
            at - corner,
            self.scroll,
            self.editor.module().kind,
            self.editor.rows(),
            self.editor.module().channels(),
        )
    }

    fn grid_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match self.target(event.position) {
            Some(Target::Header(channel)) => self.toggle_mute(channel, event.modifiers.alt),
            Some(Target::Cell(cursor)) => {
                self.editor.select(event.modifiers.shift);
                self.editor.cursor = cursor;
                self.selecting = true;
            }
            None => {}
        }
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            self.release_mouse(cx);
            return;
        }
        if self.turning_volume {
            self.turn_volume(event.position);
            cx.notify();
            return;
        }
        if self.slide(event.position) {
            cx.notify();
        } else if let Some(from) = self.pen {
            let to = self.wave_point(event.position);
            if from != to {
                self.editor.draw(from, to);
                self.pen = Some(to);
                self.share_edits();
                cx.notify();
            }
        } else if self.selecting
            && let Some(Target::Cell(cursor)) = self.target(event.position)
            && (cursor.row, cursor.channel) != (self.editor.cursor.row, self.editor.cursor.channel)
        {
            self.editor.select(true);
            self.editor.cursor = cursor;
            cx.notify();
        }
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.release_mouse(cx);
    }

    fn release_mouse(&mut self, cx: &mut Context<Self>) {
        self.selecting = false;
        self.pen = None;
        if self.release_slider(cx) {
            cx.notify();
        }
        if self.turning_volume {
            self.turning_volume = false;
            self.save_settings();
            cx.notify();
        }
    }

    fn wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let lines = match event.delta {
            ScrollDelta::Lines(lines) => lines,
            ScrollDelta::Pixels(by) => point(f32::from(by.x) / 40.0, f32::from(by.y) / 18.0),
        };
        // Slow trackpad moves are less than a line each and must still add up.
        self.wheel_rest += lines;
        let whole = point(self.wheel_rest.x.trunc(), self.wheel_rest.y.trunc());
        self.wheel_rest -= whole;
        let scroll = Scroll {
            row: self.scroll.row.saturating_add_signed(-whole.y as isize),
            channel: self.scroll.channel.saturating_add_signed(-whole.x as isize),
        };
        self.scroll = self.clamped(scroll, self.room(window));
        cx.notify();
    }

    fn wave_point(&self, at: Point<Pixels>) -> wave::Point {
        let area = self.wave_area.get();
        let len = self.editor.current_sample().data.len();
        let across = (at.x - area.origin.x) / area.size.width;
        let down = (at.y - area.origin.y) / area.size.height;
        wave::Point {
            index: ((across * len as f32).max(0.0) as usize).min(len.saturating_sub(1)),
            value: ((0.5 - down) * 256.0).clamp(-128.0, 127.0) as i8,
        }
    }

    fn wave_down(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.editor.can_draw() {
            let at = self.wave_point(event.position);
            self.editor.draw(at, at);
            self.pen = Some(at);
            self.share_edits();
            cx.notify();
        }
    }

    // --- Window ---

    fn update_title(&mut self, window: &mut Window) {
        let name = self
            .editor
            .path
            .as_deref()
            .and_then(Path::file_name)
            .map_or_else(
                || t(Text::Untitled).to_owned(),
                |name| name.to_string_lossy().into_owned(),
            );
        let dirty = self.editor.is_dirty();
        window.set_window_edited(dirty);
        let title = format!("{name}{} — {}", if dirty { " •" } else { "" }, t(Text::App));
        if self.title != title {
            window.set_window_title(&title);
            self.title = title;
        }
    }

    fn grid(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let grid = Grid {
            kind: self.editor.module().kind,
            pattern: Arc::clone(self.editor.pattern()),
            channels: self.editor.module().channels(),
            cursor: self.editor.cursor,
            selection: self.editor.selection(),
            scroll: self.scroll,
            room: self.room(window),
            muted: self.muted,
            playing: self.playing,
            recording: self.recording,
        };
        div()
            .flex_1()
            .h_full()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::grid_down))
            .on_scroll(cx.listener(Self::wheel))
            .child(grid.into_canvas())
    }
}

impl Render for Rowbeat {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.settle_scroll(window);
        self.update_title(window);
        let root = div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(style::paper())
            .text_color(style::ink())
            .text_size(px(13.0))
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(Self::key_up))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            // Any click outside a field finishes typing; the field itself starts it afterwards.
            .capture_any_mouse_down(cx.listener(|rowbeat, _, _, cx| {
                rowbeat.message = None;
                rowbeat.finish_typing();
                cx.notify();
            }));
        Self::with_actions(root, cx)
            .child(self.toolbar(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.orders(cx))
                    .child(self.grid(window, cx))
                    .child(self.right_panel(cx)),
            )
            .child(self.status(cx))
    }
}

impl Rowbeat {
    fn with_actions(root: gpui::Div, cx: &Context<Self>) -> gpui::Div {
        root.on_action(cx.listener(|this, _: &New, window, cx| this.leave(After::New, window, cx)))
            .on_action(cx.listener(|this, _: &Open, window, cx| {
                this.leave(After::Open, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Quit, window, cx| {
                this.leave(After::Quit, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Save, window, cx| this.save(false, None, window, cx)))
            .on_action(cx.listener(|this, _: &SaveAs, window, cx| {
                this.save(true, None, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Export, window, cx| this.export(window, cx)))
            .on_action(Self::edit(cx, |this, _: &Undo| this.editor.undo()))
            .on_action(Self::edit(cx, |this, _: &Redo| this.editor.redo()))
            .on_action(cx.listener(|this, _: &Cut, _, cx| this.copy(true, cx)))
            .on_action(cx.listener(|this, _: &Copy, _, cx| this.copy(false, cx)))
            .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste(cx)))
            .on_action(Self::edit(cx, |this, _: &SelectPattern| {
                this.editor.select_pattern()
            }))
            .on_action(Self::edit(cx, |this, _: &InsertRow| {
                this.editor.insert_row()
            }))
            .on_action(Self::edit(cx, |this, _: &DeleteRow| {
                this.editor.delete_row()
            }))
            .on_action(Self::edit(cx, |this, _: &SemitoneUp| this.transpose(1)))
            .on_action(Self::edit(cx, |this, _: &SemitoneDown| this.transpose(-1)))
            .on_action(Self::edit(cx, |this, _: &OctaveUp| this.transpose(12)))
            .on_action(Self::edit(cx, |this, _: &OctaveDown| this.transpose(-12)))
            .on_action(Self::edit(cx, |this, _: &PlaySong| {
                this.play(Mode::Song, 0, 0)
            }))
            .on_action(Self::edit(cx, |this, _: &PlayPattern| {
                this.play(Mode::Pattern, this.editor.order(), 0);
            }))
            .on_action(Self::edit(cx, |this, _: &Stop| this.stop()))
            .on_action(Self::edit(cx, |this, _: &ToggleRecord| {
                this.recording = !this.recording
            }))
    }

    /// A menu command that works on the song at once.
    fn edit<A: gpui::Action>(
        cx: &Context<Self>,
        change: impl Fn(&mut Self, &A) + 'static,
    ) -> impl Fn(&A, &mut Window, &mut gpui::App) + 'static {
        cx.listener(move |this, action: &A, _, cx| {
            this.message = None;
            this.finish_typing();
            change(this, action);
            this.share_edits();
            cx.notify();
        })
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};

    use super::*;

    /// The samples are empty, so typing notes does not open the sound device.
    fn open(cx: &mut TestAppContext) -> (Entity<Rowbeat>, &mut VisualTestContext) {
        cx.update(menu::install);
        cx.add_window_view(|window, cx| Rowbeat::new(None, Settings::default(), window, cx))
    }

    #[gpui::test]
    fn keys_write_notes_and_effects(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        cx.simulate_keystrokes("z q up right right right c 2 0");
        view.read_with(cx, |rowbeat, _| {
            let pattern = rowbeat.editor.pattern();
            assert_eq!(pattern.cell(0, 0).period, 428);
            assert_eq!(pattern.cell(1, 0).period, 214);
            assert_eq!(pattern.cell(1, 0).effect, 0xC);
        });
        cx.simulate_keystrokes("cmd-z cmd-z cmd-z cmd-z cmd-z");
        view.read_with(cx, |rowbeat, _| assert!(!rowbeat.editor.is_dirty()));
    }

    #[gpui::test]
    fn without_recording_the_pattern_is_safe(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        cx.simulate_keystrokes("cmd-e z backspace");
        view.read_with(cx, |rowbeat, _| assert!(!rowbeat.editor.is_dirty()));
    }

    #[gpui::test]
    fn the_title_is_typed_and_piano_keys_stay_silent_meanwhile(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        view.update(cx, |rowbeat, _| rowbeat.start_typing(Field::Title));
        cx.simulate_input("zq x");
        cx.simulate_keystrokes("backspace enter");
        view.read_with(cx, |rowbeat, _| {
            assert_eq!(rowbeat.editor.module().title, "zq");
            assert!(rowbeat.editor.pattern().is_empty());
        });
    }

    #[gpui::test]
    fn the_mouse_selects_cells_and_mutes_channels(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let cell = |x: f32, y: f32| point(px(style::LEFT + x), px(style::TOP + y));
        let (from, to) = (cell(50.0, 30.0), cell(150.0, 70.0));
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        view.read_with(cx, |rowbeat, _| {
            let block = rowbeat.editor.selection();
            assert_eq!(block.map(|b| (b.rows, b.channels)), Some((0..=2, 0..=1)));
        });
        cx.simulate_click(cell(50.0, 10.0), Modifiers::default());
        view.read_with(cx, |rowbeat, _| assert_eq!(rowbeat.muted, 1));
    }

    #[gpui::test]
    fn a_wave_is_drawn_with_the_mouse(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        view.update(cx, |rowbeat, cx| {
            rowbeat.editor.generate(wave::Shape::Square, 16);
            cx.notify();
        });
        cx.run_until_parked();
        let area = view.read_with(cx, |rowbeat, _| rowbeat.wave_area.get());
        let top = area.origin + point(px(1.0), px(0.0));
        cx.simulate_click(
            area.center() + point(px(1.0), px(0.0)),
            Modifiers::default(),
        );
        cx.simulate_click(top, Modifiers::default());
        view.read_with(cx, |rowbeat, _| {
            let data = &rowbeat.editor.current_sample().data;
            assert!(data.at(0) > 0.99 && data.at(1) > 0.99);
            assert!(data.at(8).abs() < 0.02, "{}", data.at(8));
        });
    }

    #[gpui::test]
    fn the_volume_is_dragged_and_stops_at_the_ends(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        cx.run_until_parked();
        let area = view.read_with(cx, |rowbeat, _| rowbeat.volume_area.get());
        let volume =
            |cx: &mut VisualTestContext| view.read_with(cx, |rowbeat, _| rowbeat.settings.volume);
        cx.simulate_mouse_down(area.center(), MouseButton::Left, Modifiers::default());
        assert_eq!(volume(cx), 50);
        let far_left = point(px(1.0), px(300.0));
        cx.simulate_mouse_move(far_left, MouseButton::Left, Modifiers::default());
        assert_eq!(volume(cx), 0);
        cx.simulate_mouse_up(far_left, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(area.center(), None, Modifiers::default());
        assert_eq!(volume(cx), 0);
        view.read_with(cx, |rowbeat, _| assert!(!rowbeat.editor.is_dirty()));
    }

    #[gpui::test]
    fn a_click_changes_the_theme(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        cx.run_until_parked();
        let dark = style::paper();
        let bounds = cx.debug_bounds("theme-light");
        assert!(bounds.is_some());
        cx.simulate_click(bounds.unwrap_or_default().center(), Modifiers::default());
        view.read_with(cx, |rowbeat, _| {
            assert_eq!(rowbeat.settings.theme, Theme::Light);
        });
        assert_ne!(style::paper(), dark);
    }

    #[gpui::test]
    fn a_click_changes_the_language(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        cx.run_until_parked();
        for (language, selector) in [
            (Language::Russian, "language-ru"),
            (Language::Kazakh, "language-kk"),
            (Language::English, "language-en"),
        ] {
            let bounds = cx.debug_bounds(selector);
            assert!(bounds.is_some());
            cx.simulate_click(bounds.unwrap_or_default().center(), Modifiers::default());
            view.read_with(cx, |rowbeat, _| {
                assert_eq!(rowbeat.settings.language, Some(language));
            });
            assert_eq!(text::language(), language);
        }
    }

    #[gpui::test]
    fn a_ready_sound_goes_into_the_chosen_slot(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        view.update(cx, |rowbeat, _| {
            let sound = rowbeat.editor.module().sounds()[4];
            rowbeat.editor.choose(sound);
            rowbeat.open_kit();
            rowbeat.take_from_donor(0);
            assert_eq!(rowbeat.editor.module().samples[4].name, "kick");
            assert!(rowbeat.donor.is_none());
        });
    }

    #[gpui::test]
    fn a_pattern_is_described_and_composed(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let bounds = cx.debug_bounds("compose");
        assert!(bounds.is_some(), "no compose button");
        cx.simulate_click(bounds.unwrap_or_default().center(), Modifiers::default());
        cx.simulate_input("z ночь");
        view.update(cx, |rowbeat, _| {
            assert!(rowbeat.is_describing() && rowbeat.editor.pattern().is_empty());
            let sketch = serde_json::from_str(crate::arrange::tests::SKETCH);
            rowbeat.take_sketch(0, sketch.map_err(Into::into));
            assert_eq!(rowbeat.message, None);
            assert!(!rowbeat.editor.pattern().is_empty());
            assert_eq!(rowbeat.editor.module().tempo_at(0, 1).bpm, 118);
        });
        cx.simulate_keystrokes("cmd-z escape");
        view.read_with(cx, |rowbeat, _| {
            assert!(!rowbeat.editor.is_dirty() && rowbeat.composer.is_none());
        });
    }

    #[gpui::test]
    fn a_pasted_key_is_taken_and_hidden(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        for name in ["compose", "add-key"] {
            let bounds = cx.debug_bounds(name);
            assert!(bounds.is_some(), "no {name} button");
            cx.simulate_click(bounds.unwrap_or_default().center(), Modifiers::default());
            cx.run_until_parked();
        }
        let copy = |cx: &mut VisualTestContext, text: &str| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_owned()));
            cx.simulate_keystrokes("cmd-v");
        };
        copy(cx, "sk-ant-oat01-abcd");
        view.update(cx, |rowbeat, _| {
            assert_eq!(rowbeat.message.as_deref(), Some(t(Text::KeyUnknown)));
            assert_eq!(rowbeat.key_ending(), None);
        });
        cx.simulate_keystrokes(&["backspace"; 17].join(" "));
        copy(cx, "sk-ant-api03-ab\ncd\n");
        view.update(cx, |rowbeat, _| {
            assert_eq!(rowbeat.message, None);
            assert_eq!(rowbeat.key_ending(), Some("abcd"));
            assert!(rowbeat.editor.pattern().is_empty());
        });
    }

    #[gpui::test]
    fn the_toolbar_saves_and_opens_songs(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let path = std::env::temp_dir().join(format!("rowbeat-{}.rowbeat", std::process::id()));
        let click = |cx: &mut VisualTestContext, button: &'static str| {
            let bounds = cx.debug_bounds(button);
            assert!(bounds.is_some(), "no {button} button");
            cx.simulate_click(bounds.unwrap_or_default().center(), Modifiers::default());
        };
        cx.simulate_keystrokes("z");
        click(cx, "save");
        cx.simulate_new_path_selection(|_| Some(path.clone()));
        cx.run_until_parked();
        view.read_with(cx, |rowbeat, _| assert!(!rowbeat.editor.is_dirty()));
        // A song of Rowbeat is saved again without asking.
        cx.simulate_keystrokes("x cmd-s");
        cx.run_until_parked();
        view.read_with(cx, |rowbeat, _| assert!(!rowbeat.editor.is_dirty()));

        cx.simulate_keystrokes("cmd-n");
        view.read_with(cx, |rowbeat, _| {
            assert!(rowbeat.editor.pattern().is_empty());
        });
        click(cx, "open");
        cx.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
        cx.run_until_parked();
        view.read_with(cx, |rowbeat, _| {
            assert_eq!(rowbeat.editor.pattern().cell(0, 0).period, 428);
            assert_eq!(rowbeat.editor.path.as_ref(), Some(&path));
        });
        assert!(std::fs::remove_file(&path).is_ok());
    }

    #[gpui::test]
    fn a_song_is_exported_and_an_exported_one_is_saved_under_a_new_name(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let base = std::env::temp_dir().join(format!("rowbeat-export-{}", std::process::id()));
        let (exported, saved) = (base.with_extension("mod"), base.with_extension("rowbeat"));
        cx.simulate_keystrokes("z cmd-shift-e");
        cx.simulate_new_path_selection(|_| Some(exported.clone()));
        cx.run_until_parked();
        view.read_with(cx, |rowbeat, _| {
            assert!(rowbeat.editor.is_dirty() && rowbeat.editor.path.is_none());
            assert_eq!(rowbeat.message, Some(text::exported(&exported)));
        });
        let bytes = std::fs::read(&exported).unwrap_or_default();
        assert_eq!(bytes.get(1080..1084), Some(&b"8CHN"[..]));

        view.update_in(cx, |rowbeat, window, cx| {
            rowbeat.load(&exported, window, cx)
        });
        cx.simulate_keystrokes("x cmd-s");
        cx.simulate_new_path_selection(|_| Some(saved.clone()));
        cx.run_until_parked();
        view.read_with(cx, |rowbeat, _| {
            assert!(!rowbeat.editor.is_dirty());
            assert_eq!(rowbeat.editor.path.as_ref(), Some(&saved));
        });
        assert!(std::fs::remove_file(&exported).is_ok() && std::fs::remove_file(&saved).is_ok());
    }

    #[gpui::test]
    fn a_slider_of_the_generator_makes_a_sound_in_one_undo_step(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let bounds = |cx: &mut VisualTestContext, name: &'static str| {
            let bounds = cx.debug_bounds(name);
            assert!(bounds.is_some(), "no {name}");
            bounds.unwrap_or_default()
        };
        let generator = bounds(cx, "generator").center();
        cx.simulate_click(generator, Modifiers::default());
        cx.run_until_parked();
        let slider = bounds(cx, "slider-decay_ms");
        // The mouse is not let go: that would play the sound on a device.
        cx.simulate_mouse_down(slider.center(), MouseButton::Left, Modifiers::default());
        let right = point(slider.right() + px(50.0), slider.center().y);
        cx.simulate_mouse_move(right, MouseButton::Left, Modifiers::default());
        view.update(cx, |rowbeat, _| {
            let sample = rowbeat.editor.current_sample();
            assert_eq!(sample.synth.map(|synth| synth.decay_ms), Some(3000));
            assert_eq!(sample.name, crate::synth::NAME);
            rowbeat.editor.undo();
            assert!(!rowbeat.editor.is_dirty());
        });
        view.update(cx, |rowbeat, _| rowbeat.start_typing(Field::SampleName));
        cx.simulate_input("boom");
        cx.simulate_keystrokes("enter");
        let done = bounds(cx, "done").center();
        cx.simulate_click(done, Modifiers::default());
        view.read_with(cx, |rowbeat, _| {
            assert!(rowbeat.generator.is_none());
            assert_eq!(rowbeat.editor.current_sample().name, "boom");
        });
    }

    #[gpui::test]
    fn a_sound_file_goes_into_the_chosen_sample(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let path = std::env::temp_dir().join(format!("Бас bass-{}.wav", std::process::id()));
        assert!(std::fs::write(&path, crate::recording::tests::wav(22050)).is_ok());
        view.update(cx, |rowbeat, _| {
            let sound = rowbeat.editor.module().sounds()[3];
            rowbeat.editor.choose(sound);
            let recording = file::import(&path);
            assert!(recording.is_ok());
            if let Ok(recording) = recording {
                rowbeat.take_recording(&recording, &path);
            }
            let sample = &rowbeat.editor.module().samples[3];
            assert!(sample.name.starts_with("bass-") && !sample.data.is_empty());
            assert!(rowbeat.message.is_none());
            rowbeat.editor.undo();
            assert!(!rowbeat.editor.is_dirty());
        });
        assert!(std::fs::remove_file(&path).is_ok());
    }

    #[gpui::test]
    fn a_failed_design_is_explained(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        view.update(cx, |rowbeat, cx| {
            rowbeat.toggle_generator(cx);
            let sound = rowbeat.editor.sound();
            let refusal = crate::composer::ComposerError::Refused("no".to_owned());
            rowbeat.take_design(sound, Err(refusal), cx);
            assert!(rowbeat.message.is_some() && !rowbeat.editor.is_dirty());
        });
    }

    #[gpui::test]
    fn a_name_is_copied_and_pasted_without_touching_the_notes(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        cx.simulate_keystrokes("z up cmd-c down");
        view.update(cx, |rowbeat, _| rowbeat.start_typing(Field::Title));
        cx.simulate_input("song");
        cx.simulate_keystrokes("cmd-x");
        cx.simulate_keystrokes("cmd-v cmd-v cmd-c enter");
        let copied = cx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(copied.as_deref(), Some("songsong"));
        view.read_with(cx, |rowbeat, _| {
            assert_eq!(*rowbeat.editor.module().title, *"songsong");
            assert_eq!(rowbeat.editor.pattern().cell(0, 0).period, 428);
            assert_eq!(rowbeat.editor.pattern().cell(1, 0).period, 0);
        });
    }

    #[gpui::test]
    fn an_xm_under_the_name_of_mod_opens_and_is_edited(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let path = std::env::temp_dir().join(format!("rowbeat-xm-{}.mod", std::process::id()));
        let song = crate::xm::tests::song();
        assert!(file::export(&song, &path).is_ok());
        view.update_in(cx, |rowbeat, window, cx| {
            rowbeat.load(&path, window, cx);
            let sound = rowbeat.editor.module().sounds()[5];
            rowbeat.editor.choose(sound);
        });
        assert!(std::fs::remove_file(&path).is_ok());
        cx.simulate_keystrokes("z 1 up up right right right 4 0 up up x");
        cx.simulate_keystrokes("pagedown end down");
        view.read_with(cx, |rowbeat, _| {
            assert_eq!(*rowbeat.editor.module().title, song.title);
            let pattern = rowbeat.editor.pattern();
            let cell = pattern.cell(0, 0);
            assert_eq!((cell.key, cell.sample), (49, 5));
            assert_eq!(pattern.cell(1, 0).key, crate::module::KEY_OFF);
            assert_eq!((cell.volume, pattern.cell(1, 0).volume), (0x50, 0x10));
            assert_eq!(rowbeat.editor.cursor.row, 19);
        });
    }

    #[gpui::test]
    fn an_it_opens_with_its_muted_channels_and_is_edited(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        let path = std::env::temp_dir().join(format!("rowbeat-it-{}.mod", std::process::id()));
        assert!(file::export(&crate::it::tests::song(), &path).is_ok());
        view.update_in(cx, |rowbeat, window, cx| {
            rowbeat.load(&path, window, cx);
            let sounds = rowbeat.editor.module().sounds();
            if let Some(&sound) = sounds.iter().find(|sound| sound.index == 4) {
                rowbeat.editor.choose(sound);
            }
        });
        assert!(std::fs::remove_file(&path).is_ok());
        cx.simulate_keystrokes("z ` up up right right right p right 3 up 2 right right d");
        view.read_with(cx, |rowbeat, _| {
            assert_eq!(rowbeat.muted, 4);
            let cell = |row| rowbeat.editor.pattern().cell(row, 0);
            assert_eq!((cell(0).key, cell(0).sample), (61, 5));
            assert_eq!(cell(1).key, crate::module::KEY_CUT);
            assert!(rowbeat.editor.is_dirty());
        });
    }

    #[gpui::test]
    fn a_file_that_is_no_song_is_refused_aloud(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        view.update_in(cx, |rowbeat, window, cx| {
            rowbeat.load(Path::new("/nowhere/song.mod"), window, cx);
        });
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer(t(Text::Understood));
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt());
    }

    #[gpui::test]
    fn the_window_stays_open_until_the_song_is_saved_or_given_up(cx: &mut TestAppContext) {
        let (view, cx) = open(cx);
        cx.simulate_keystrokes("z");
        let close = |rowbeat: &mut Rowbeat, window: &mut Window, cx: &mut Context<Rowbeat>| {
            rowbeat.may_close(window, cx)
        };
        assert!(!view.update_in(cx, close));
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer(t(Text::Cancel));
        cx.run_until_parked();
        view.read_with(cx, |rowbeat, _| assert!(rowbeat.editor.is_dirty()));
        cx.simulate_keystrokes("cmd-z");
        assert!(view.update_in(cx, close));
    }
}
