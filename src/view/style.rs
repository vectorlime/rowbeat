//! Colours, sizes and the few widgets of the window: ink on paper with one accent.

use std::cell::Cell;

use gpui::{
    ClickEvent, Context, Div, ElementId, Hsla, SharedString, Stateful, Window, div, prelude::*, px,
    rgb,
};

use super::icon::Icon;
use crate::text;
use crate::theme::{Palette, Theme};

pub const MONO: &str = "Menlo";
pub const TOP: f32 = 48.0;
pub const BOTTOM: f32 = 28.0;
pub const LEFT: f32 = 204.0;
pub const RIGHT: f32 = 356.0;

thread_local! {
    /// The window is drawn on one thread, and so are its canvases.
    static THEME: Cell<Theme> = Cell::default();
}

pub fn set_theme(theme: Theme) {
    THEME.set(theme);
}

fn colour(pick: impl Fn(&Palette) -> u32) -> Hsla {
    rgb(pick(THEME.get().palette())).into()
}

pub fn paper() -> Hsla {
    colour(|palette| palette.paper)
}

pub fn ink() -> Hsla {
    colour(|palette| palette.ink)
}

pub fn muted() -> Hsla {
    colour(|palette| palette.muted)
}

pub fn faint() -> Hsla {
    colour(|palette| palette.faint)
}

pub fn line() -> Hsla {
    colour(|palette| palette.line)
}

pub fn beat() -> Hsla {
    colour(|palette| palette.beat)
}

pub fn selected() -> Hsla {
    colour(|palette| palette.selected)
}

pub fn accent() -> Hsla {
    colour(|palette| palette.accent)
}

pub fn note() -> Hsla {
    colour(|palette| palette.note)
}

pub fn sample() -> Hsla {
    colour(|palette| palette.sample)
}

pub fn effect() -> Hsla {
    colour(|palette| palette.effect)
}

/// The channel's own colour, if the theme has them.
pub fn channel(index: usize) -> Option<Hsla> {
    let channels = THEME.get().palette().channels;
    channels
        .get(index % channels.len().max(1))
        .map(|&own| rgb(own).into())
}

/// What is on a button.
pub struct Face {
    icon: Option<Icon>,
    label: Option<SharedString>,
    hint: Option<&'static str>,
}

impl Face {
    pub fn new(icon: Icon, label: &'static str) -> Self {
        Self {
            icon: Some(icon),
            label: Some(label.into()),
            hint: None,
        }
    }

    /// The name shows only under the pointer.
    pub fn icon_only(icon: Icon, name: &'static str) -> Self {
        Self {
            icon: Some(icon),
            label: None,
            hint: Some(name),
        }
    }
}

impl<T: Into<SharedString>> From<T> for Face {
    fn from(label: T) -> Self {
        Self {
            icon: None,
            label: Some(label.into()),
            hint: None,
        }
    }
}

struct Hint(&'static str);

impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .border_1()
            .border_color(faint())
            .rounded(px(4.0))
            .bg(paper())
            .text_color(ink())
            .text_size(px(12.0))
            .child(self.0)
    }
}

pub fn button<V: 'static>(
    id: impl Into<ElementId>,
    face: impl Into<Face>,
    pressed: bool,
    cx: &Context<V>,
    action: impl Fn(&mut V, &ClickEvent, &mut Window, &mut Context<V>) + 'static,
) -> Stateful<Div> {
    let (background, text, hover) = if pressed {
        (ink(), paper(), ink())
    } else {
        (paper(), ink(), beat())
    };
    let Face { icon, label, hint } = face.into();
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .gap(px(5.0))
        .px_2()
        .h(px(28.0))
        .border_1()
        .border_color(if pressed { ink() } else { faint() })
        .rounded(px(4.0))
        .bg(background)
        .text_color(text)
        .hover(move |style| style.bg(hover))
        .cursor_pointer()
        .children(icon.map(|icon| icon.draw(text)))
        .children(label)
        .when_some(hint, |button, hint| {
            button.tooltip(move |_, cx| cx.new(|_| Hint(hint)).into())
        })
        .on_click(cx.listener(action))
}

/// A round sample of the theme's colours; its name shows under the pointer.
pub fn swatch<V: 'static>(
    theme: Theme,
    cx: &Context<V>,
    action: impl Fn(&mut V, &ClickEvent, &mut Window, &mut Context<V>) + 'static,
) -> Stateful<Div> {
    let Palette { paper, accent, .. } = theme.palette();
    let border = if theme == THEME.get() { ink() } else { line() };
    div()
        .id(theme.key())
        .flex_none()
        .size(px(18.0))
        .flex()
        .items_center()
        .justify_center()
        .border_2()
        .border_color(border)
        .rounded_full()
        .bg(rgb(*paper))
        .cursor_pointer()
        .child(div().size(px(8.0)).rounded_full().bg(rgb(*accent)))
        .tooltip(move |_, cx| cx.new(|_| Hint(text::theme(theme))).into())
        .on_click(cx.listener(action))
}

pub fn heading(label: &'static str) -> Div {
    div().text_color(muted()).child(label)
}
