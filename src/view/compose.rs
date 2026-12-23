//! The panel where a pattern is described in words and composed by Claude Code.

use std::sync::Arc;

use gpui::{ClipboardItem, Context, Div, KeyDownEvent, Task, div, prelude::*, px};

use super::Rowbeat;
use super::icon::Icon;
use super::style::{self, Face, button, heading};
use crate::arrange::{Sketch, arrange};
use crate::composer::{self, ApiKey, ComposerError, Job, Request};
use crate::module::Pattern;
use crate::text::{self, Text, t};

const MAX_DESCRIPTION: usize = 500;
const MAX_KEY: usize = 500;
/// The name of the key in the system's keychain.
const KEY_PLACE: &str = "rowbeat-claude-token";
const KEY_USER: &str = "claude";

/// What the keyboard writes into.
#[derive(Default)]
enum Input {
    #[default]
    Nothing,
    Description,
    Key(String),
}

/// How Claude Code is reached, for both the composer and the generator of sounds.
#[derive(Default)]
pub(super) enum Access {
    /// The keychain has not been asked yet.
    #[default]
    Unread,
    /// The system may be asking for permission meanwhile.
    Loading,
    /// Without a key Claude Code uses its own login.
    Known(Option<ApiKey>),
}

pub(super) struct Composer {
    description: String,
    input: Input,
    /// Dropping it cancels the request.
    request: Option<Task<()>>,
}

impl Composer {
    fn push(&mut self, text: &str) {
        let (field, limit) = match &mut self.input {
            Input::Nothing => return,
            Input::Description => (&mut self.description, MAX_DESCRIPTION),
            Input::Key(key) => (key, MAX_KEY),
        };
        let room = limit.saturating_sub(field.chars().count());
        let typed = text
            .chars()
            .map(|c| if c.is_whitespace() { ' ' } else { c })
            .filter(|c| !c.is_control());
        field.extend(typed.take(room));
    }
}

impl Rowbeat {
    pub(super) fn toggle_composer(&mut self, cx: &Context<Self>) {
        if self.composer.is_none() {
            self.read_access(cx);
        }
        self.composer = match self.composer {
            Some(_) => None,
            None => Some(Composer {
                description: String::new(),
                input: Input::Description,
                request: None,
            }),
        };
    }

    /// Asks the keychain once a launch: it may ask the user.
    pub(super) fn read_access(&mut self, cx: &Context<Self>) {
        if matches!(self.access, Access::Unread) {
            self.access = Access::Loading;
            Self::load_key(cx);
        }
    }

    /// What a request goes with; a message says why there is nothing yet.
    pub(super) fn known_access(&mut self) -> Option<Option<&ApiKey>> {
        match &self.access {
            Access::Known(key) => Some(key.as_ref()),
            Access::Unread | Access::Loading => {
                self.message = Some(t(Text::KeyLoading).to_owned());
                None
            }
        }
    }

    fn load_key(cx: &Context<Self>) {
        let stored = cx.read_credentials(KEY_PLACE);
        cx.spawn(async move |this, cx| {
            let stored = stored.await;
            let shown = this.update(cx, |rowbeat, cx| {
                let key = match stored {
                    Ok(Some((_, secret))) => {
                        let key = str::from_utf8(&secret).ok().and_then(ApiKey::parse);
                        if key.is_none() {
                            // Earlier versions kept tokens of subscriptions here.
                            Self::report_store(cx.delete_credentials(KEY_PLACE), cx);
                        }
                        key
                    }
                    Ok(None) => None,
                    Err(error) => {
                        rowbeat.message = Some(text::key_store_failed(&error));
                        None
                    }
                };
                if matches!(rowbeat.access, Access::Loading) {
                    rowbeat.access = Access::Known(key);
                }
                cx.notify();
            });
            if let Err(error) = shown {
                log::debug!("the window closed before the key was read: {error}");
            }
        })
        .detach();
    }

    /// Takes the typed key into use and keeps it for the next launches.
    fn accept_key(&mut self, cx: &Context<Self>) {
        let Some(composer) = &mut self.composer else {
            return;
        };
        let Input::Key(typed) = &composer.input else {
            return;
        };
        let Some(key) = ApiKey::parse(typed) else {
            self.message = Some(t(Text::KeyUnknown).to_owned());
            return;
        };
        let saved = cx.write_credentials(KEY_PLACE, KEY_USER, key.secret().as_bytes());
        composer.input = Input::Description;
        self.access = Access::Known(Some(key));
        Self::report_store(saved, cx);
    }

    fn forget_key(&mut self, cx: &Context<Self>) {
        self.access = Access::Known(None);
        Self::report_store(cx.delete_credentials(KEY_PLACE), cx);
    }

    pub(super) fn report_store<E: std::fmt::Display + 'static>(
        done: Task<Result<(), E>>,
        cx: &Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let Err(error) = done.await else {
                return;
            };
            log::warn!("the keychain failed: {error}");
            let shown = this.update(cx, |rowbeat, cx| {
                rowbeat.message = Some(text::key_store_failed(&error));
                cx.notify();
            });
            if let Err(error) = shown {
                log::debug!("the window closed before the keychain answered: {error}");
            }
        })
        .detach();
    }

    pub(super) fn is_describing(&self) -> bool {
        self.composer
            .as_ref()
            .is_some_and(|c| !matches!(c.input, Input::Nothing))
    }

    #[cfg(test)]
    pub(super) fn key_ending(&self) -> Option<&str> {
        match &self.access {
            Access::Known(key) => key.as_ref().map(ApiKey::ending),
            Access::Unread | Access::Loading => None,
        }
    }

    pub(super) fn stop_describing(&mut self) {
        if let Some(composer) = &mut self.composer {
            composer.input = Input::Nothing;
        }
    }

    pub(super) fn type_description(&mut self, event: &KeyDownEvent, cx: &Context<Self>) {
        let Some(composer) = &mut self.composer else {
            return;
        };
        match event.keystroke.key.as_str() {
            "enter" if !event.is_held => match composer.input {
                Input::Key(_) => self.accept_key(cx),
                Input::Nothing | Input::Description => self.compose(cx),
            },
            "enter" | "tab" => {}
            "escape" => composer.input = Input::Nothing,
            "backspace" => {
                match &mut composer.input {
                    Input::Key(key) => key.pop(),
                    Input::Nothing | Input::Description => composer.description.pop(),
                };
            }
            _ => {
                if let Some(typed) = &event.keystroke.key_char {
                    composer.push(typed);
                }
            }
        }
    }

    /// An API key stays where it is: it is secret.
    pub(super) fn copy_description(&mut self, cut: bool, cx: &Context<Self>) {
        if let Some(composer) = &mut self.composer
            && !matches!(composer.input, Input::Key(_))
        {
            cx.write_to_clipboard(ClipboardItem::new_string(composer.description.clone()));
            if cut {
                composer.description.clear();
            }
        }
    }

    pub(super) fn paste_description(&mut self, cx: &Context<Self>) {
        let copied = cx.read_from_clipboard().and_then(|item| item.text());
        if let (Some(composer), Some(text)) = (&mut self.composer, copied) {
            composer.push(&text);
            if matches!(composer.input, Input::Key(_)) {
                self.accept_key(cx);
            }
        }
    }

    fn compose(&mut self, cx: &Context<Self>) {
        let Some(composer) = &self.composer else {
            return;
        };
        let wish = composer.description.trim();
        if wish.is_empty() || composer.request.is_some() {
            return;
        }
        // Playback moves the current place, so the pattern remembers where it was asked for.
        let order = self.editor.order();
        let question = composer::question(wish, self.editor.module(), order);
        let Some(key) = self.known_access() else {
            return;
        };
        let started = Request::start(Job::Pattern, question, key);
        let Some(composer) = &mut self.composer else {
            return;
        };
        let (request, pipes) = match started {
            Ok(started) => started,
            Err(error) => {
                self.message = Some(text::composer_error(&error));
                return;
            }
        };
        composer.input = Input::Nothing;
        let answer = cx
            .background_executor()
            .spawn(async move { pipes.talk::<Sketch>() });
        composer.request = Some(cx.spawn(async move |this, cx| {
            let sketch = answer.await;
            drop(request);
            let shown = this.update(cx, |rowbeat, cx| {
                rowbeat.take_sketch(order, sketch);
                cx.notify();
            });
            if let Err(error) = shown {
                log::debug!("the window closed before the answer: {error}");
            }
        }));
    }

    pub(super) fn take_sketch(&mut self, order: usize, sketch: Result<Sketch, ComposerError>) {
        if let Some(composer) = &mut self.composer {
            composer.request = None;
        }
        let sketch = match sketch {
            Ok(sketch) => sketch,
            Err(error) => {
                log::warn!("{error}");
                self.message = Some(text::composer_error(&error));
                return;
            }
        };
        let patterns = &self.editor.module().patterns;
        let first = patterns.iter().map(Arc::as_ref).all(Pattern::is_empty);
        match self.editor.add_arrangement(order, &arrange(&sketch, first)) {
            Ok(()) => self.after_order_edit(),
            Err(reason) => self.message = Some(text::no_room(reason).to_owned()),
        }
    }

    pub(super) fn composer_panel(
        &self,
        panel: Div,
        composer: &Composer,
        cx: &Context<Self>,
    ) -> Div {
        let describing = matches!(composer.input, Input::Description);
        let shown = if describing {
            format!("{}▏", composer.description)
        } else {
            composer.description.clone()
        };
        let action = if composer.request.is_some() {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(heading(t(Text::Composing)).flex_1())
                .child(button(
                    "cancel",
                    Face::new(Icon::Stop, t(Text::Cancel)),
                    false,
                    cx,
                    |this, _, _, cx| {
                        if let Some(composer) = &mut this.composer {
                            composer.request = None;
                        }
                        cx.notify();
                    },
                ))
        } else {
            div().flex().child(button(
                "start",
                Face::new(Icon::Compose, t(Text::Compose)),
                false,
                cx,
                |this, _, _, cx| {
                    this.compose(cx);
                    cx.notify();
                },
            ))
        };
        panel
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(heading(t(Text::ComposeHint)).flex_1())
                    .child(button(
                        "close",
                        Face::icon_only(Icon::Close, t(Text::Close)),
                        false,
                        cx,
                        |this, _, _, cx| {
                            this.composer = None;
                            cx.notify();
                        },
                    )),
            )
            .child(
                div()
                    .id("description")
                    .w_full()
                    .min_h(px(120.0))
                    .p_2()
                    .border_1()
                    .border_color(if describing {
                        style::accent()
                    } else {
                        style::line()
                    })
                    .rounded(px(4.0))
                    .cursor_text()
                    .child(shown)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(composer) = &mut this.composer {
                            composer.input = Input::Description;
                        }
                        cx.notify();
                    })),
            )
            .child(action)
            .child(div().flex_1())
            .child(self.access_row(composer, cx))
    }

    fn access_row(&self, composer: &Composer, cx: &Context<Self>) -> Div {
        if let Input::Key(typed) = &composer.input {
            return div()
                .flex()
                .flex_col()
                .gap_1()
                .child(heading(t(Text::KeyHint)))
                .child(
                    div()
                        .w_full()
                        .p_2()
                        .border_1()
                        .border_color(style::accent())
                        .rounded(px(4.0))
                        .child(format!("{}▏", "•".repeat(typed.chars().count()))),
                );
        }
        let row = div()
            .flex()
            .items_center()
            .gap_2()
            .child(heading(t(Text::Access)).flex_none());
        match &self.access {
            Access::Unread | Access::Loading => row.child(t(Text::KeyLoading)),
            Access::Known(key) => {
                let change = if key.is_some() {
                    button(
                        "forget-key",
                        Face::new(Icon::Remove, t(Text::Remove)),
                        false,
                        cx,
                        |this, _, _, cx| {
                            this.forget_key(cx);
                            cx.notify();
                        },
                    )
                } else {
                    button("add-key", t(Text::AddKey), false, cx, |this, _, _, cx| {
                        if let Some(composer) = &mut this.composer {
                            composer.input = Input::Key(String::new());
                        }
                        cx.notify();
                    })
                    .debug_selector(|| "add-key".to_owned())
                };
                row.child(div().flex_1().child(text::access(key.as_ref())))
                    .child(change)
            }
        }
    }
}
