# Rowbeat

[Русский](README.ru.md)

A music editor for MOD, XM, S3M and IT: up to 32 channels, up to 64 in IT. The format is recognized by the contents,
even if the file is named `.mod`. Songs are saved as `.rowbeat` and exported to their tracker format. A new song is
a MOD.

![Rowbeat with a 12-channel song open](docs/screenshot.png)

The interface language is chosen at the bottom right (EN, RU, KK); until then it follows the system, with English
for languages other than Russian and Kazakh.

```
cargo run --release
cargo run --release -- song.mod
```

## Files

The "Open…" (`Cmd+O`) and "Save" (`Cmd+S`) buttons are at the top left. Save under another name — `Cmd+Shift+S`,
new song — `Cmd+N`.

"Save" writes a `.rowbeat` file: the song together with the settings of sounds made in the generator. A MOD, XM, S3M
or IT opened for editing is saved as `.rowbeat` under a new name. For other trackers — "File → Export…"
(`Cmd+Shift+E`): the song in its own format, the sounds stay, their settings do not.

## Getting started

1. Pick a sample on the right and press a button with a waveform. The wave can be edited with the mouse.
   Drums, bass, a string and other ready-made sounds are under "Sounds". "From a file…" takes a WAV, MP3 or OGG
   straight into the chosen sample, or lists the samples of another song. In both lists a click plays the sound.

   A sound file becomes a plain sample: stereo is mixed to mono, it plays at its own pitch on C-2 (C-4 in XM and
   S3M, C-5 in IT). In a MOD it turns 8-bit and a long one loses quality to fit 128 KB; XM, S3M and IT keep it
   16-bit, and the song grows like a WAV would. Only the first ~95 seconds at 44.1 kHz are taken. Songs without
   such sounds are not affected.
2. Put the cursor into the pattern and play on the keyboard.
3. Space plays from the cursor, again — stops.

## Sound generator

The "Generator" button under the samples makes the chosen sample, empty or not, from a few settings; the panel
shows which one and has its name. Settings: a wave, pitch, a pitch bend at
the start, noise, attack, decay and hold (zero plays once, like drums). Start from a preset — kick, snare, hi-hat,
tom, bass, pluck, lead, pad — and move the sliders; the sound plays when a slider is let go. Every change is undone
with `Cmd+Z`; "Done" closes the panel. Drums, basses and synthesizer sounds come out well; real instruments such as a piano or a voice cannot
be made this way.

At the bottom of the panel a sound can be described in words: Claude Code picks the settings (the same access as for
"Compose"; it receives only the description).

## Volume, theme and language

At the bottom right. The listening volume changes only the sound in the program; the file stays the same.
Themes are the colored circles: dark, light, blue, green, violet, rose. The choice is remembered, as is the language.
In dark themes notes, samples, effects and channels have different colors.

## Compose with AI

The "Compose" button under the pattern list: describe the music and press `Enter`. The pattern appears at the
current place if it is empty, or right after it, continuing what is written. It needs Claude Code installed and
logged in; it receives the description and the notes of the last pattern.

Instead of the login you can give an API key (`sk-ant-api…`, pay as you go): in the same panel at the bottom,
"API key…", then `Cmd+V`. The key is kept in the macOS Keychain.

## Keys

| Keys | Action |
|---|---|
| `Z S X D C V G B H N J M` | lower octave |
| `Q 2 W 3 E R 5 T 6 Y 7 U` | upper octave |
| `[` `]` | change octave |
| `0–9`, `A–F` | sample number, effect and its value |
| arrows, `Tab`, `Page Up/Down`, `Home/End` | movement; `Shift` with arrows selects |
| `1` in the note column | note off (XM, S3M, IT) |
| `` ` `` in the note column | note cut (S3M, IT) |
| `0–4`, `-` `+` `D U S V P L R M` | volume column (XM): volume or command |
| `G H K L P R T X` | extra effects (XM) |
| `V P`, in IT also `A`–`H` | volume column command (S3M, IT), followed by a number |
| `A`–`Z` in the effect column | S3M and IT effects |
| `Delete` | erase under the cursor or the selection |
| `Space` | play from the cursor or stop |
| `Enter` | repeat the pattern |
| `Cmd+Enter` | song from the start |
| `Cmd+E` | turn note recording on or off |
| `Cmd+I`, `Cmd+Delete` | insert or delete a row in the channel |
| `Cmd+↑/↓`, with `Shift` | shift notes by a semitone, by an octave |
| `Cmd+Z`, `Cmd+Shift+Z` | undo, redo |

Clicking a channel name mutes it, with `Option` — leaves only that channel playing.
What the effect under the cursor does is shown at the bottom of the window.

## Linux and Windows

The program is written for macOS; it has not been built or run on Linux and Windows, and it is not guaranteed to
work there.

What the build needs:

- Linux (Debian, Ubuntu): `sudo apt install build-essential pkg-config libasound2-dev libfontconfig-dev
  libfreetype-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libvulkan1` and a video driver with Vulkan.
- Windows: Rust with the MSVC toolchain (Visual Studio Build Tools, "Desktop development with C++").

Differences from macOS:

- Shortcuts are defined only for `Cmd` so far; on Linux and Windows that is the `Super` / `Win` key, not `Ctrl`.
- Settings are kept in `~/.config/rowbeat/settings.txt` (on Windows — in the user folder).
- The API key is kept in the system password store: Secret Service (GNOME Keyring, KWallet) on Linux, Credential
  Manager on Windows.

## License

MIT, see `LICENSE`. Licenses of the libraries used are in `THIRD-PARTY-LICENSES.md`; when distributing the built
program, include both files.
