//! Everything around the pattern: toolbar, order list, samples and the status line.

use gpui::{
    Bounds, Context, Div, MouseButton, Pixels, SharedString, Stateful, Window, canvas, div, fill,
    point, prelude::*, px, size,
};

use super::icon::Icon;
use super::style::{self, Face, button, heading, swatch};
use super::{After, Donor, Rowbeat};
use crate::editor::{Column, Field, NewOrder};
use crate::module::{Marker, Module, Sample, Sound};
use crate::player::Mode;
use crate::settings::MAX_LISTENING;
use crate::text::{self, Language, Text, t};
use crate::theme::Theme;
use crate::wave::{LENGTHS, Shape};

const LIST_ROW: f32 = 22.0;
/// Has a button inside.
const DONOR_ROW: f32 = 32.0;
const WAVE_HEIGHT: f32 = 120.0;
const MOST_PER_PIXEL: usize = 256;
/// The round handle of the volume slider.
pub(super) const KNOB: f32 = 12.0;

impl Rowbeat {
    pub(super) fn toolbar(&self, cx: &Context<Self>) -> impl IntoElement {
        let module = self.editor.module();
        div()
            .flex_none()
            .h(px(style::TOP))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(style::line())
            .child(
                button(
                    "open",
                    Face::new(Icon::Open, t(Text::Open)),
                    false,
                    cx,
                    |this, _, window, cx| this.leave(After::Open, window, cx),
                )
                .debug_selector(|| "open".to_owned()),
            )
            .child(
                button(
                    "save",
                    Face::new(Icon::Save, t(Text::Save)),
                    false,
                    cx,
                    |this, _, window, cx| this.save(false, None, window, cx),
                )
                .debug_selector(|| "save".to_owned()),
            )
            .child(button(
                "song",
                Face::new(Icon::Play, t(Text::PlaySong)),
                false,
                cx,
                |this, _, _, cx| {
                    this.play(Mode::Song, 0, 0);
                    cx.notify();
                },
            ))
            .child(button(
                "pattern",
                Face::new(Icon::Repeat, t(Text::PlayPattern)),
                false,
                cx,
                |this, _, _, cx| {
                    this.play(Mode::Pattern, this.editor.order(), 0);
                    cx.notify();
                },
            ))
            .child(button(
                "stop",
                Face::new(Icon::Stop, t(Text::Stop)),
                false,
                cx,
                |this, _, _, cx| {
                    this.stop();
                    cx.notify();
                },
            ))
            .child(button(
                "record",
                Face::new(Icon::Record, t(Text::Record)),
                self.recording,
                cx,
                |this, _, _, cx| {
                    this.recording = !this.recording;
                    cx.notify();
                },
            ))
            .child(stepper(
                "octave",
                Text::Octave,
                self.editor.octave,
                cx,
                |this, more| {
                    this.change_octave(if more { 1 } else { -1 });
                },
            ))
            .child(stepper(
                "step",
                Text::Step,
                self.editor.step,
                cx,
                |this, more| {
                    this.change_step(if more { 1 } else { -1 });
                },
            ))
            .child(stepper(
                "channels",
                Text::Channels,
                module.channels(),
                cx,
                |this, more| {
                    this.change_channels(more);
                },
            ))
            .child(div().flex_1().min_w_0().child(self.field(Field::Title, cx)))
    }

    /// A value that turns into a line of text to type over when clicked.
    pub(super) fn field(&self, field: Field, cx: &Context<Self>) -> impl IntoElement + use<> {
        let typing = self.typing.as_ref().filter(|typing| typing.field == field);
        let value = typing.map_or_else(
            || self.editor.field(field),
            |typing| format!("{}▏", typing.text),
        );
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(heading(text::field(field)).flex_none())
            .child(
                div()
                    .id(text::field(field))
                    .flex_1()
                    .min_w_0()
                    .h(px(24.0))
                    .px_2()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .border_1()
                    .border_color(if typing.is_some() {
                        style::accent()
                    } else {
                        style::line()
                    })
                    .rounded(px(4.0))
                    .cursor_text()
                    .child(value)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.start_typing(field);
                        cx.notify();
                    })),
            )
    }

    pub(super) fn orders(&self, cx: &Context<Self>) -> impl IntoElement {
        let rows = self.editor.module().orders.iter().enumerate();
        let list = rows.map(|(index, pattern)| {
            let pattern = match self.editor.module().marker_at(index) {
                Some(Marker::Skip) => "+++".to_owned(),
                Some(Marker::End) => "---".to_owned(),
                None => format!("{pattern:03}"),
            };
            let label = format!("{index:03}    {pattern}");
            list_row(("order", index), label, index == self.editor.order()).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.editor.go_to(index);
                    if this.playing {
                        this.play(Mode::Song, index, 0);
                    }
                    cx.notify();
                },
            ))
        });
        let add = |id, icon, label, kind| {
            button(
                id,
                Face::new(icon, t(label)),
                false,
                cx,
                move |this, _, _, cx| {
                    if !this.editor.add_order(kind) {
                        this.message = Some(t(Text::SongFull).to_owned());
                    }
                    this.after_order_edit();
                    cx.notify();
                },
            )
        };
        let change = |id, face: Face, change: fn(&mut Self)| {
            button(id, face, false, cx, move |this, _, _, cx| {
                change(this);
                this.after_order_edit();
                cx.notify();
            })
        };
        div()
            .flex_none()
            .w(px(style::LEFT))
            .h_full()
            .p_2()
            .flex()
            .flex_col()
            .gap_2()
            .border_r_1()
            .border_color(style::line())
            .when(
                self.editor.module().kind.pattern_rows().is_some(),
                |panel| panel.child(self.field(Field::Rows, cx)),
            )
            .child(heading(t(Text::Orders)))
            .child(
                div()
                    .id("orders")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.orders_scroll)
                    .children(list),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(change("up", "↑".into(), |this| {
                        this.editor.move_order(-1)
                    }))
                    .child(change("down", "↓".into(), |this| {
                        this.editor.move_order(1)
                    }))
                    .child(change("previous", "−".into(), |this| {
                        this.editor.change_pattern(-1)
                    }))
                    .child(change("next", "+".into(), |this| {
                        this.editor.change_pattern(1)
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(add("add", Icon::New, Text::AddPattern, NewOrder::Empty))
                    .child(add(
                        "repeat",
                        Icon::Repeat,
                        Text::RepeatPattern,
                        NewOrder::SamePattern,
                    ))
                    .child(add(
                        "copy",
                        Icon::Copy,
                        Text::CopyPattern,
                        NewOrder::PatternCopy,
                    ))
                    .child(change(
                        "remove",
                        Face::new(Icon::Remove, t(Text::Remove)),
                        |this| this.editor.remove_order(),
                    ))
                    .child(
                        button(
                            "compose",
                            Face::new(Icon::Compose, t(Text::Compose)),
                            self.composer.is_some(),
                            cx,
                            |this, _, _, cx| {
                                this.toggle_composer(cx);
                                cx.notify();
                            },
                        )
                        .debug_selector(|| "compose".to_owned()),
                    ),
            )
    }

    pub(super) fn after_order_edit(&mut self) {
        self.orders_scroll.scroll_to_item(self.editor.order());
        self.share_edits();
    }

    pub(super) fn right_panel(&self, cx: &Context<Self>) -> impl IntoElement {
        let panel = div()
            .flex_none()
            .w(px(style::RIGHT))
            .h_full()
            .p_2()
            .flex()
            .flex_col()
            .gap_2()
            .border_l_1()
            .border_color(style::line());
        match (&self.composer, &self.donor, &self.generator) {
            (Some(composer), _, _) => self.composer_panel(panel, composer, cx),
            (None, Some(donor), _) => self.donor_panel(panel, donor, cx),
            (None, None, Some(generator)) => self.generator_panel(panel, generator, cx),
            (None, None, None) => self.samples_panel(panel, cx),
        }
    }

    fn samples_panel(&self, panel: Div, cx: &Context<Self>) -> Div {
        let module = self.editor.module();
        let list = module
            .sounds()
            .into_iter()
            .enumerate()
            .map(|(line, sound)| {
                let is_empty = module.samples[sound.sample].data.is_empty();
                let chosen = sound == self.editor.sound();
                list_row(("sample", line), sample_label(module, sound), chosen)
                    .when(is_empty, |row| row.text_color(style::muted()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.editor.choose(sound);
                        cx.notify();
                    }))
            });
        let shapes = Shape::ALL.into_iter().map(|shape| {
            button(
                text::shape(shape),
                Face::icon_only(shape.into(), text::shape(shape)),
                false,
                cx,
                move |this, _, _, cx| {
                    this.editor.generate(shape, this.wave_len);
                    this.share_edits();
                    cx.notify();
                },
            )
        });
        let lengths = LENGTHS.into_iter().map(|len| {
            button(
                ("length", len),
                len.to_string(),
                len == self.wave_len,
                cx,
                {
                    move |this, _, _, cx| {
                        this.wave_len = len;
                        cx.notify();
                    }
                },
            )
        });
        let kind = module.kind;
        let has_instruments = !module.instruments.is_empty();
        let pair = |left, right| {
            div()
                .flex()
                .gap_2()
                .child(div().flex_1().min_w_0().child(self.field(left, cx)))
                .child(div().flex_1().min_w_0().child(self.field(right, cx)))
        };
        panel
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(heading(t(Text::Samples)).flex_1())
                    .child(button(
                        "kit",
                        Face::new(Icon::Sounds, t(Text::Kit)),
                        false,
                        cx,
                        |this, _, _, cx| {
                            this.open_kit();
                            cx.notify();
                        },
                    ))
                    .child(button(
                        "take",
                        Face::new(Icon::Import, t(Text::TakeFromMod)),
                        false,
                        cx,
                        |this, _, window, cx| {
                            this.open_donor(window, cx);
                        },
                    ))
                    .child(button(
                        "clear",
                        Face::new(Icon::Remove, t(Text::ClearSample)),
                        false,
                        cx,
                        |this, _, _, cx| {
                            this.editor.clear_sample();
                            this.share_edits();
                            cx.notify();
                        },
                    )),
            )
            .child(
                div()
                    .id("samples")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.samples_scroll)
                    .children(list),
            )
            .when(has_instruments, |panel| {
                panel.child(self.field(Field::InstrumentName, cx))
            })
            .child(self.field(Field::SampleName, cx))
            .child(if kind.has_letters() {
                pair(Field::Volume, Field::Rate)
            } else {
                pair(Field::Volume, Field::Finetune)
            })
            .when(kind.is_xm(), |panel| {
                panel.child(pair(Field::Panning, Field::Relative))
            })
            .when(kind.is_it(), |panel| {
                panel.child(self.field(Field::Panning, cx))
            })
            .child(self.field(Field::LoopStart, cx))
            .child(self.field(Field::LoopLength, cx))
            .child(self.wave(cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(shapes)
                    .child(div().flex_1())
                    .child(
                        button(
                            "generator",
                            Face::new(Icon::Synth, t(Text::Generator)),
                            false,
                            cx,
                            |this, _, _, cx| {
                                this.toggle_generator(cx);
                                cx.notify();
                            },
                        )
                        .debug_selector(|| "generator".to_owned()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(heading(t(Text::WaveLength)).flex_1())
                    .children(lengths),
            )
    }

    pub(super) fn wave(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let sample = self.editor.current_sample().clone();
        let hint = if sample.data.is_empty() {
            t(Text::EmptySample).into()
        } else if self.editor.can_draw() {
            t(Text::DrawHint).into()
        } else {
            text::sample_size(sample.data.bytes())
        };
        let area = self.wave_area.clone();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .h(px(WAVE_HEIGHT))
                    .border_1()
                    .border_color(style::faint())
                    .when(self.editor.can_draw(), |frame| frame.cursor_crosshair())
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::wave_down))
                    .child(
                        canvas(
                            move |bounds, _, _| area.set(bounds),
                            move |bounds, (), window, _| paint_wave(&sample, bounds, window),
                        )
                        .size_full(),
                    ),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(style::muted())
                    .child(hint),
            )
    }

    fn donor_panel(&self, panel: Div, donor: &Donor, cx: &Context<Self>) -> Div {
        let sounds = donor.module.sounds().into_iter().enumerate();
        let list: Vec<_> = sounds
            .filter(|(_, sound)| !donor.module.samples[sound.sample].data.is_empty())
            .map(|(line, sound)| {
                let index = sound.sample;
                list_row(("donor", line), sample_label(&donor.module, sound), false)
                    .h(px(DONOR_ROW))
                    .child(div().flex_1())
                    .child(button(
                        ("take", line),
                        Face::new(Icon::Take, t(Text::Take)),
                        false,
                        cx,
                        {
                            move |this, _, _, cx| {
                                this.take_from_donor(index);
                                cx.stop_propagation();
                                cx.notify();
                            }
                        },
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.listen_to_donor(index);
                        cx.notify();
                    }))
            })
            .collect();
        panel
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(donor.name.clone()),
                    )
                    .child(button(
                        "close",
                        Face::new(Icon::Close, t(Text::Close)),
                        false,
                        cx,
                        |this, _, _, cx| {
                            this.donor = None;
                            cx.notify();
                        },
                    )),
            )
            .when(list.is_empty(), |panel| panel.child(t(Text::DonorEmpty)))
            .child(
                div()
                    .id("donor")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(list),
            )
    }

    /// Fills the chosen slot and goes back to the song's samples.
    pub(super) fn take_from_donor(&mut self, index: usize) {
        if let Some(donor) = self.donor.take() {
            self.editor
                .take_sample(&donor.module.samples[index], donor.module.kind);
            self.share_edits();
        }
    }

    pub(super) fn status(&self, cx: &Context<Self>) -> impl IntoElement {
        let cell = self.editor.cell();
        let kind = self.editor.module().kind;
        let (message, colour): (SharedString, _) = match &self.message {
            Some(message) => (message.clone().into(), style::accent()),
            None => (
                match self.editor.cursor.column {
                    Column::VolumeCommand | Column::VolumeHigh | Column::VolumeLow => {
                        text::volume_command(cell.volume, kind)
                    }
                    _ => text::effect(cell.effect, cell.param, kind),
                }
                .unwrap_or_default()
                .into(),
                style::muted(),
            ),
        };
        div()
            .flex_none()
            .h(px(style::BOTTOM))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .border_t_1()
            .border_color(style::line())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_color(colour)
                    .child(message),
            )
            .child(heading(t(Text::Listening)).flex_none())
            .child(self.volume_slider(cx))
            .child(
                div()
                    .flex_none()
                    .w(px(40.0))
                    .child(text::percent(self.settings.volume)),
            )
            .child(heading(t(Text::Theme)).flex_none())
            .children(Theme::ALL.map(|theme| {
                swatch(theme, cx, move |this, _, _, cx| {
                    this.choose_theme(theme);
                    cx.notify();
                })
                .debug_selector(move || format!("theme-{}", theme.key()))
            }))
            .child(heading(t(Text::Language)).flex_none().ml_2())
            .children(Language::ALL.map(|language| {
                button(
                    language.key(),
                    language.label(),
                    language == text::language(),
                    cx,
                    move |this, _, _, cx| {
                        this.choose_language(language, cx);
                        cx.notify();
                    },
                )
                .h(px(22.0))
                .debug_selector(move || format!("language-{}", language.key()))
            }))
    }

    fn volume_slider(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let area = self.volume_area.clone();
        let part = f32::from(self.settings.volume) / f32::from(MAX_LISTENING);
        div()
            .flex_none()
            .w(px(120.0))
            .h_full()
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::volume_down))
            .child(
                canvas(
                    move |bounds, _, _| area.set(bounds),
                    move |bounds, (), window, _| paint_slider(part, bounds, window),
                )
                .size_full(),
            )
    }
}

fn stepper(
    name: &'static str,
    label: Text,
    value: usize,
    cx: &Context<Rowbeat>,
    change: impl Fn(&mut Rowbeat, bool) + Copy + 'static,
) -> Div {
    let side = |sign: &'static str, more: bool| {
        button(
            (name, usize::from(more)),
            sign,
            false,
            cx,
            move |this, _, _, cx| {
                change(this, more);
                cx.notify();
            },
        )
    };
    div()
        .flex_none()
        .ml_2()
        .flex()
        .items_center()
        .gap_1()
        .child(heading(t(label)))
        .child(side("−", false))
        .child(
            div()
                .w(px(20.0))
                .flex()
                .justify_center()
                .child(value.to_string()),
        )
        .child(side("+", true))
}

fn list_row(
    id: (&'static str, usize),
    label: impl Into<SharedString>,
    current: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .h(px(LIST_ROW))
        .px_1()
        .flex()
        .items_center()
        .whitespace_nowrap()
        .overflow_hidden()
        .font_family(style::MONO)
        .text_size(px(12.0))
        .rounded(px(3.0))
        .when(current, |row| row.bg(style::selected()))
        .when(!current, |row| row.hover(|style| style.bg(style::beat())))
        .cursor_pointer()
        .child(label.into())
}

/// The number and the name. Further samples of one instrument follow it without a number.
pub(super) fn sample_label(module: &Module, sound: Sound) -> String {
    let sample = module.samples[sound.sample].name.as_str();
    let number = text::sound_number(sound.index + 1, module.kind);
    let Some(instrument) = module.instruments.get(sound.index) else {
        return format!("{number} {sample}");
    };
    if instrument
        .first_sample()
        .is_some_and(|first| first != sound.sample)
    {
        format!("   {sample}")
    } else if instrument.name.is_empty() {
        format!("{number} {sample}")
    } else {
        format!("{number} {}", instrument.name)
    }
}

pub(super) fn paint_slider(part: f32, bounds: Bounds<Pixels>, window: &mut Window) {
    const RAIL: f32 = 4.0;
    let (width, middle) = (
        f32::from(bounds.size.width),
        f32::from(bounds.size.height) / 2.0,
    );
    let at = part * (width - KNOB);
    let mut bar = |x: f32, w: f32, h: f32, colour| {
        let corner = bounds.origin + point(px(x), px(middle - h / 2.0));
        let area = Bounds::new(corner, size(px(w), px(h)));
        window.paint_quad(fill(area, colour).corner_radii(px(h / 2.0)));
    };
    bar(0.0, width, RAIL, style::faint());
    bar(0.0, at + KNOB / 2.0, RAIL, style::accent());
    bar(at, KNOB, KNOB, style::ink());
}

/// One vertical bar per pixel, from the lowest to the highest value it covers.
fn paint_wave(sample: &Sample, bounds: Bounds<Pixels>, window: &mut Window) {
    let data = &sample.data;
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let mut bar = |x: f32, y: f32, w: f32, h: f32, colour| {
        let corner = bounds.origin + point(px(x), px(y));
        window.paint_quad(fill(Bounds::new(corner, size(px(w), px(h))), colour));
    };
    if data.is_empty() {
        bar(0.0, height / 2.0, width, 1.0, style::line());
        return;
    }
    let len = data.len() as f32;
    if sample.loop_len > 0 {
        let x = sample.loop_start as f32 / len * width;
        bar(
            x,
            0.0,
            sample.loop_len as f32 / len * width,
            height,
            style::beat(),
        );
    }
    bar(0.0, height / 2.0, width, 1.0, style::line());
    let y_of = |value: f32| (0.5 - value / 2.0) * (height - 2.0);
    let mut previous = data.at(0);
    for x in 0..width as usize {
        let at = |x: usize| ((x as f32 / width * len) as usize).min(data.len() - 1);
        let covered = at(x)..at(x + 1).max(at(x) + 1);
        let last = covered.end - 1;
        // Long recordings have hundreds of values per pixel; a part of them shows the shape.
        let stride = (covered.len() / MOST_PER_PIXEL).max(1);
        let (low, high) = covered
            .step_by(stride)
            .map(|index| data.at(index))
            .fold((previous, previous), |(low, high), v| {
                (low.min(v), high.max(v))
            });
        let top = y_of(high);
        bar(x as f32, top, 1.0, y_of(low) - top + 2.0, style::ink());
        previous = data.at(last);
    }
}
