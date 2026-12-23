//! Rowbeat: an editor of MOD music.

mod arrange;
mod audio;
mod bytes;
mod composer;
mod convert;
mod editor;
mod file;
mod format;
mod it;
mod keys;
mod kit;
mod module;
mod player;
mod project;
mod recording;
mod s3m;
mod settings;
mod synth;
mod text;
mod theme;
mod view;
mod wave;
mod xm;

use std::path::PathBuf;

use gpui::{
    App, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size,
};

use settings::Settings;
use text::{Language, Text, t};
use view::Rowbeat;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let path = std::env::args_os().nth(1).map(PathBuf::from);
    gpui_platform::application().run(move |cx: &mut App| {
        let settings = Settings::load();
        text::set_language(settings.language.unwrap_or_else(Language::system));
        view::menu::install(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1390.0), px(860.0)),
                cx,
            ))),
            window_min_size: Some(size(px(1160.0), px(600.0))),
            titlebar: Some(TitlebarOptions {
                title: Some(t(Text::App).into()),
                ..TitlebarOptions::default()
            }),
            ..WindowOptions::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| Rowbeat::new(path, settings, window, cx))
        })
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
