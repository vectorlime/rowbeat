//! The panel where the chosen sound is made from a few settings, by hand or from words.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Bounds, ClipboardItem, Context, Div, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point,
    Task, canvas, div, prelude::*, px,
};

use super::Rowbeat;
use super::icon::Icon;
use super::panels::{KNOB, paint_slider};
use super::style::{self, Face, button, heading};
use crate::composer::{ComposerError, Design, Job, Request};
use crate::editor::Field;
use crate::module::{Note, Sound};
use crate::player::Command;
use crate::synth::{Preset, Setting, Synth, Wave};
use crate::text::{self, Text, t};

const MAX_WISH: usize = 300;
/// A held sound is heard this long when there is no key to let go.
const HEARD: Duration = Duration::from_millis(1200);
const LABEL: f32 = 104.0;
const VALUE: f32 = 56.0;
const SLIDER: f32 = 24.0;

pub(super) struct Generator {
    wish: String,
    typing: bool,
    /// Dropping it cancels the request.
    request: Option<Task<()>>,
    /// The slider held with the mouse, and whether its move has made an undo step yet.
    held: Option<(Setting, bool)>,
    areas: Rc<[Cell<Bounds<Pixels>>; Setting::ALL.len()]>,
}

impl Rowbeat {
    pub(super) fn toggle_generator(&mut self, cx: &Context<Self>) {
        if self.generator.is_some() {
            self.generator = None;
            return;
        }
        self.read_access(cx);
        self.donor = None;
        self.composer = None;
        self.generator = Some(Generator {
            wish: String::new(),
            typing: false,
            request: None,
            held: None,
            areas: Rc::new(std::array::from_fn(|_| Cell::default())),
        });
    }

    /// The settings of the chosen sound, or where a sound not made by them starts.
    fn current_synth(&self) -> Synth {
        self.editor
            .current_sample()
            .synth
            .unwrap_or_else(|| Preset::Lead.synth())
    }

    /// One undo step that is heard at once. `name` is for a new sound, see `Editor::synthesize`.
    fn make_sound(&mut self, synth: Synth, name: Option<&str>, cx: &Context<Self>) {
        self.editor.synthesize(synth, name, false);
        self.share_edits();
        self.audition(cx);
    }

    /// Plays the chosen sound at its natural pitch; a held one stops by itself.
    pub(super) fn audition(&mut self, cx: &Context<Self>) {
        let module = Arc::clone(self.editor.module());
        let Some(note) = Note::from_key(module.kind.middle().into()) else {
            return;
        };
        let held = self.editor.current_sample().loop_len > 0;
        self.preview(module, self.editor.sound().sample, note);
        if held && self.audio.is_some() {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(HEARD).await;
                let stopped = this.update(cx, |rowbeat, _| {
                    if rowbeat.audio.is_some() {
                        rowbeat.send(Command::StopPreview);
                    }
                });
                if let Err(error) = stopped {
                    log::debug!("the window closed before the sound stopped: {error}");
                }
            })
            .detach();
        }
    }

    // --- Sliders ---

    fn slider_down(&mut self, setting: Setting, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if let Some(generator) = &mut self.generator {
            generator.held = Some((setting, false));
            self.slide(event.position);
        }
        cx.notify();
    }

    /// Returns whether the held slider has moved.
    pub(super) fn slide(&mut self, at: Point<Pixels>) -> bool {
        let Some(generator) = &self.generator else {
            return false;
        };
        let Some((setting, opened)) = generator.held else {
            return false;
        };
        let Some(index) = Setting::ALL.iter().position(|&s| s == setting) else {
            return false;
        };
        let area = generator.areas[index].get();
        let way = f32::from(area.size.width) - KNOB;
        let along = f32::from(at.x - area.origin.x) - KNOB / 2.0;
        let value = setting.at_part(along / way.max(1.0));
        let synth = setting.with(self.current_synth(), value);
        if self.editor.current_sample().synth == Some(synth) {
            return false;
        }
        let made = self.editor.synthesize(synth, None, opened);
        if let Some(generator) = &mut self.generator {
            generator.held = Some((setting, opened || made));
        }
        self.share_edits();
        true
    }

    /// Returns whether a slider was let go; its sound is heard then.
    pub(super) fn release_slider(&mut self, cx: &Context<Self>) -> bool {
        let Some(generator) = &mut self.generator else {
            return false;
        };
        if generator.held.take().is_none() {
            return false;
        }
        self.audition(cx);
        true
    }

    // --- Words ---

    pub(super) fn is_wishing(&self) -> bool {
        self.generator.as_ref().is_some_and(|g| g.typing)
    }

    pub(super) fn stop_wishing(&mut self) {
        if let Some(generator) = &mut self.generator {
            generator.typing = false;
        }
    }

    fn push_wish(&mut self, typed: &str) {
        if let Some(generator) = &mut self.generator {
            let room = MAX_WISH.saturating_sub(generator.wish.chars().count());
            let typed = typed
                .chars()
                .map(|c| if c.is_whitespace() { ' ' } else { c })
                .filter(|c| !c.is_control());
            generator.wish.extend(typed.take(room));
        }
    }

    pub(super) fn type_wish(&mut self, event: &KeyDownEvent, cx: &Context<Self>) {
        let Some(generator) = &mut self.generator else {
            return;
        };
        match event.keystroke.key.as_str() {
            "enter" if !event.is_held => self.invent(cx),
            "enter" | "tab" => {}
            "escape" => generator.typing = false,
            "backspace" => {
                generator.wish.pop();
            }
            _ => {
                if let Some(typed) = event.keystroke.key_char.clone() {
                    self.push_wish(&typed);
                }
            }
        }
    }

    pub(super) fn copy_wish(&mut self, cut: bool, cx: &Context<Self>) {
        if let Some(generator) = &mut self.generator {
            cx.write_to_clipboard(ClipboardItem::new_string(generator.wish.clone()));
            if cut {
                generator.wish.clear();
            }
        }
    }

    pub(super) fn paste_wish(&mut self, cx: &Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.push_wish(&text);
        }
    }

    /// Asks Claude Code for the settings of the described sound.
    fn invent(&mut self, cx: &Context<Self>) {
        let Some(generator) = &self.generator else {
            return;
        };
        let wish = generator.wish.trim();
        if wish.is_empty() || generator.request.is_some() {
            return;
        }
        let question = format!("Description: {wish}\n");
        let Some(key) = self.known_access() else {
            return;
        };
        let started = Request::start(Job::Sound, question, key);
        let Some(generator) = &mut self.generator else {
            return;
        };
        let (request, pipes) = match started {
            Ok(started) => started,
            Err(error) => {
                self.message = Some(text::composer_error(&error));
                return;
            }
        };
        generator.typing = false;
        // The answer goes where it was asked for, even if another sound is chosen meanwhile.
        let sound = self.editor.sound();
        let answer = cx
            .background_executor()
            .spawn(async move { pipes.talk::<Design>() });
        generator.request = Some(cx.spawn(async move |this, cx| {
            let design = answer.await;
            drop(request);
            let shown = this.update(cx, |rowbeat, cx| {
                rowbeat.take_design(sound, design, cx);
                cx.notify();
            });
            if let Err(error) = shown {
                log::debug!("the window closed before the answer: {error}");
            }
        }));
    }

    pub(super) fn take_design(
        &mut self,
        sound: Sound,
        design: Result<Design, ComposerError>,
        cx: &Context<Self>,
    ) {
        if let Some(generator) = &mut self.generator {
            generator.request = None;
        }
        match design {
            Ok(design) => {
                self.editor.choose(sound);
                self.make_sound(design.synth.clamped(), Some(&design.name), cx);
            }
            Err(error) => {
                log::warn!("{error}");
                self.message = Some(text::composer_error(&error));
            }
        }
    }

    // --- Panel ---

    pub(super) fn generator_panel(
        &self,
        panel: Div,
        generator: &Generator,
        cx: &Context<Self>,
    ) -> Div {
        let module = self.editor.module();
        let sample = self.editor.current_sample();
        let synth = self.current_synth();
        let has_instruments = !module.instruments.is_empty();
        let waves = Wave::ALL.into_iter().map(|wave| {
            let shape = wave.shape();
            button(
                ("synth-wave", wave as usize),
                Face::icon_only(shape.into(), text::shape(shape)),
                sample.synth.is_some_and(|made| made.wave == wave),
                cx,
                move |this, _, _, cx| {
                    let synth = Synth {
                        wave,
                        ..this.current_synth()
                    };
                    this.make_sound(synth, None, cx);
                    cx.notify();
                },
            )
        });
        let presets = Preset::ALL.into_iter().map(|preset| {
            button(
                ("preset", preset as usize),
                text::preset(preset),
                false,
                cx,
                move |this, _, _, cx| {
                    this.make_sound(preset.synth(), Some(preset.name()), cx);
                    cx.notify();
                },
            )
            .debug_selector(move || format!("preset-{}", preset.name()))
        });
        let sliders = Setting::ALL
            .into_iter()
            .enumerate()
            .map(|(index, setting)| {
                Self::slider(setting, &synth, Rc::clone(&generator.areas), index, cx)
            });
        panel
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(heading(t(Text::Generator)).flex_1())
                    .child(
                        button(
                            "done",
                            Face::new(Icon::Take, t(Text::Done)),
                            false,
                            cx,
                            |this, _, _, cx| {
                                this.generator = None;
                                cx.notify();
                            },
                        )
                        .debug_selector(|| "done".to_owned()),
                    ),
            )
            .child(
                div()
                    .id("generator")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_color(style::accent()).child(text::writes_into(
                        &text::sound_number(self.editor.sound().index + 1, module.kind),
                        has_instruments,
                    )))
                    .when(has_instruments, |panel| {
                        panel.child(self.field(Field::InstrumentName, cx))
                    })
                    .child(self.field(Field::SampleName, cx))
                    .child(div().flex().flex_wrap().gap_1().children(waves))
                    .child(div().flex().flex_wrap().gap_1().children(presets))
                    .children(sliders)
                    .child(self.wave(cx))
                    .child(div().flex().child(button(
                        "listen",
                        Face::new(Icon::Play, t(Text::Listen)),
                        false,
                        cx,
                        |this, _, _, cx| {
                            this.audition(cx);
                            cx.notify();
                        },
                    )))
                    .child(Self::wish_box(generator, cx)),
            )
    }

    fn slider(
        setting: Setting,
        synth: &Synth,
        areas: Rc<[Cell<Bounds<Pixels>>; Setting::ALL.len()]>,
        index: usize,
        cx: &Context<Self>,
    ) -> Div {
        let value = setting.of(synth);
        let part = setting.part(value);
        div()
            .flex()
            .items_center()
            .gap_2()
            .h(px(SLIDER))
            .child(
                div()
                    .flex_none()
                    .w(px(LABEL))
                    .text_color(style::muted())
                    .child(text::setting(setting)),
            )
            .child(
                div()
                    .id(("slider", index))
                    .flex_1()
                    .h_full()
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event, _, cx| this.slider_down(setting, event, cx)),
                    )
                    .child(
                        canvas(
                            move |bounds, _, _| areas[index].set(bounds),
                            move |bounds, (), window, _| paint_slider(part, bounds, window),
                        )
                        .size_full(),
                    )
                    .debug_selector(move || format!("slider-{}", setting.key())),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(VALUE))
                    .flex()
                    .justify_end()
                    .child(text::setting_value(setting, value)),
            )
    }

    fn wish_box(generator: &Generator, cx: &Context<Self>) -> Div {
        let shown = if generator.typing {
            format!("{}▏", generator.wish)
        } else {
            generator.wish.clone()
        };
        let action = if generator.request.is_some() {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(heading(t(Text::Inventing)).flex_1())
                .child(button(
                    "cancel",
                    Face::new(Icon::Stop, t(Text::Cancel)),
                    false,
                    cx,
                    |this, _, _, cx| {
                        if let Some(generator) = &mut this.generator {
                            generator.request = None;
                        }
                        cx.notify();
                    },
                ))
        } else {
            div().flex().child(button(
                "invent",
                Face::new(Icon::Compose, t(Text::Invent)),
                false,
                cx,
                |this, _, _, cx| {
                    this.invent(cx);
                    cx.notify();
                },
            ))
        };
        div()
            .flex()
            .flex_col()
            .gap_2()
            .pt_2()
            .child(heading(t(Text::SoundHint)))
            .child(
                div()
                    .id("wish")
                    .w_full()
                    .min_h(px(56.0))
                    .p_2()
                    .border_1()
                    .border_color(if generator.typing {
                        style::accent()
                    } else {
                        style::line()
                    })
                    .rounded(px(4.0))
                    .cursor_text()
                    .child(shown)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(generator) = &mut this.generator {
                            generator.typing = true;
                        }
                        cx.notify();
                    }))
                    .debug_selector(|| "wish".to_owned()),
            )
            .child(action)
    }
}
