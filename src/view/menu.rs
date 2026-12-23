//! The menu bar and its shortcuts.

use gpui::{App, KeyBinding, Menu, MenuItem, actions};

use crate::text::{Text, t};

actions!(
    rowbeat,
    [
        New,
        Open,
        Save,
        SaveAs,
        Export,
        Quit,
        Undo,
        Redo,
        Cut,
        Copy,
        Paste,
        SelectPattern,
        InsertRow,
        DeleteRow,
        SemitoneUp,
        SemitoneDown,
        OctaveUp,
        OctaveDown,
        PlaySong,
        PlayPattern,
        Stop,
        ToggleRecord,
    ]
);

pub fn install(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-n", New, None),
        KeyBinding::new("cmd-o", Open, None),
        KeyBinding::new("cmd-s", Save, None),
        KeyBinding::new("cmd-shift-s", SaveAs, None),
        KeyBinding::new("cmd-shift-e", Export, None),
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-z", Undo, None),
        KeyBinding::new("cmd-shift-z", Redo, None),
        KeyBinding::new("cmd-x", Cut, None),
        KeyBinding::new("cmd-c", Copy, None),
        KeyBinding::new("cmd-v", Paste, None),
        KeyBinding::new("cmd-a", SelectPattern, None),
        KeyBinding::new("cmd-i", InsertRow, None),
        KeyBinding::new("cmd-backspace", DeleteRow, None),
        KeyBinding::new("cmd-up", SemitoneUp, None),
        KeyBinding::new("cmd-down", SemitoneDown, None),
        KeyBinding::new("cmd-shift-up", OctaveUp, None),
        KeyBinding::new("cmd-shift-down", OctaveDown, None),
        KeyBinding::new("cmd-enter", PlaySong, None),
        KeyBinding::new("cmd-shift-enter", PlayPattern, None),
        KeyBinding::new("cmd-.", Stop, None),
        KeyBinding::new("cmd-e", ToggleRecord, None),
    ]);
    set_menus(cx);
}

/// Called again when the language changes.
pub fn set_menus(cx: &mut App) {
    cx.set_menus([
        Menu::new(t(Text::App)).items([MenuItem::action(t(Text::Quit), Quit)]),
        Menu::new(t(Text::MenuFile)).items([
            MenuItem::action(t(Text::New), New),
            MenuItem::action(t(Text::Open), Open),
            MenuItem::separator(),
            MenuItem::action(t(Text::Save), Save),
            MenuItem::action(t(Text::SaveAs), SaveAs),
            MenuItem::action(t(Text::Export), Export),
        ]),
        Menu::new(t(Text::MenuEdit)).items([
            MenuItem::action(t(Text::Undo), Undo),
            MenuItem::action(t(Text::Redo), Redo),
            MenuItem::separator(),
            MenuItem::action(t(Text::Cut), Cut),
            MenuItem::action(t(Text::Copy), Copy),
            MenuItem::action(t(Text::Paste), Paste),
            MenuItem::action(t(Text::SelectAll), SelectPattern),
            MenuItem::separator(),
            MenuItem::action(t(Text::InsertRow), InsertRow),
            MenuItem::action(t(Text::DeleteRow), DeleteRow),
            MenuItem::separator(),
            MenuItem::action(t(Text::SemitoneUp), SemitoneUp),
            MenuItem::action(t(Text::SemitoneDown), SemitoneDown),
            MenuItem::action(t(Text::OctaveUp), OctaveUp),
            MenuItem::action(t(Text::OctaveDown), OctaveDown),
        ]),
        Menu::new(t(Text::MenuPlay)).items([
            MenuItem::action(t(Text::PlaySong), PlaySong),
            MenuItem::action(t(Text::PlayPattern), PlayPattern),
            MenuItem::action(t(Text::Stop), Stop),
            MenuItem::separator(),
            MenuItem::action(t(Text::Record), ToggleRecord),
        ]),
    ]);
}
