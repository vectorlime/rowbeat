# Rowbeat — a tracker music editor

A desktop application (Rust · GPUI 0.3 · cpal). Opens MOD, XM, S3M and IT, saves its own `.rowbeat` and exports to
the song's tracker format, by the user's decision. WAV, MP3 and Ogg Vorbis are read into a sample
(`src/recording.rs`); nothing is written to them.

Run: `cargo run` or `cargo run -- song.mod`. Checks: `cargo fmt --check`, `cargo clippy --all-targets`, `cargo test`,
after changing dependencies — `cargo deny check advisories bans` and
`cargo about generate about.hbs -o THIRD-PARTY-LICENSES.md` (library licenses; the allowed ones are in `about.toml`).

## Layout

- `src/module.rs` — the song in memory and the format limits (`Kind`). In MOD a note is a `period`, in the others a
  `key`. The number in a cell is a sample, or an instrument where there are `instruments`; the rows of the sound list
  come from `sounds()`. An XM instrument has its own samples in a row in the shared `samples`, an IT instrument
  (`Traits`) has a keyboard table. `254` and `255` in the S3M and IT order are markers, not patterns.
  Patterns and sample data live in `Arc`: copying the module for undo and for audio is almost free.
- `src/convert.rs` — converting notes and samples between formats; XM is the intermediary.
- `src/bytes.rs` — reading and writing numbers and names (CP437) for the PC formats; MOD names are Latin-1.
- `src/s3m.rs`, `src/it.rs` — S3M and IT; `src/it/unpack.rs` — compressed IT samples (written uncompressed). There are
  always 99 samples and instruments in memory; the empty tail is not written. AdLib is not supported, stereo is mixed
  down to mono.
- `src/xm.rs` — reading and writing XM. There are always 128 instruments in memory; the empty tail is not written.
  Stereo samples are mixed down to mono, compressed ones are not supported; foreign blocks at the end of the file
  (ModPlug) are lost.
- `src/project.rs` — the `.rowbeat` file: a header, JSON notes (the generator settings of sounds, keyed by number and
  part as in `sounds()`) and the song in its tracker format. A newer `version` is refused.
- `src/format.rs` — recognizes the format by the contents; reading and writing MOD. 1–32 channels are read (`M.K.`,
  `xCHN`, `xxCH` and related tags); `FLT8` and 15-sample files are not supported. MOD stores the number of patterns
  only in the order table, so a pattern left out of the song is written through its last place.
- `src/player.rs` — the player: commands in, stereo frames out, no device and no window. Runs in the audio thread: do
  not allocate, do not block. `E0x` and `EFx` are silent.
- `src/player/xm.rs` — an XM channel: envelopes, the volume column, FastTracker II effects. The row order is shared by
  all formats.
- `src/player/letters.rs` — S3M and IT channels: letter effects, the filter, notes that keep sounding after a new note
  in the channel. Of the MIDI macros only the first one, the filter, plays.
- `src/audio.rs` — the cpal stream and the command queue. Modules handed over are remembered in `lent` so that memory
  is freed outside the audio thread. The device opens on the first sound and again after a failure.
- `src/editor.rs` — everything that can be done to a song, and undo. No window. Every change goes through `edit`.
- `src/synth.rs` — the sound generator: a few settings (`Setting`, `Preset`) render a MOD sample. The settings live
  in `Sample::synth` and are dropped when the values are drawn or replaced by a wave.
- `src/recording.rs` — sound files decoded by symphonia into an S3M sample at its own rate; `Sample::converted`
  fits it into the song's format. Stereo becomes mono; the length is capped.
- `src/kit.rs` — ready-made sounds computed by formulas: no recordings by others may be in the kit. They sound natural
  at C-2; for the window this is an ordinary module samples are taken from. A new sound is an entry in `sounds`.
- `src/theme.rs` — color themes; a new one is a `Theme` variant, a palette and a name in each language of `text`;
  a test checks readability.
- `src/settings.rs` — the theme, listening volume and language between launches
  (`~/Library/Application Support/rowbeat/settings.txt`, outside macOS `~/.config/rowbeat/settings.txt`). Not part of
  the song: no undo, the MOD does not change.
- `src/composer.rs` — a request to the installed Claude Code (`claude --print`, without tools and user settings): the
  output follows the JSON schema of a `Job`: a pattern sketch or a sound design. Access is Claude Code's own login or an API key: it lives in the
  Keychain and never reaches the settings or the log. Do not accept or store subscription tokens: Anthropic's rules
  forbid this to third-party programs. `src/arrange.rs` lays the sketch out into a 12-channel pattern; it does not
  depend on who composed it.
- `src/wave.rs` — built-in waves and drawing. `src/file.rs` — files. `src/keys.rs` — piano keys.
- `src/text.rs` — all interface texts. The language is the user's choice from the settings, otherwise the system
  locale: Russian for `ru`, Kazakh for `kk`, English for everything else. Switching it rebuilds the menu.
  `src/text/en.rs`, `ru.rs` and `kk.rs` have the same functions; a new text goes into each of them, a new language is
  one more module and a `Language` variant.
- `src/view/` — the window: `mod.rs` — state, keys, mouse, files; `grid.rs` — the pattern on a canvas; `compose.rs` —
  the "Compose" panel and access to Claude; `generate.rs` — the generator panel; `panels.rs` — panels; `menu.rs` — menu and shortcuts; `icon.rs` — icons from `assets/icons/`
  (our own, 16×16, the color comes from the button); `style.rs` — current theme colors, sizes, the button.

## Rules

- The version in `Cargo.toml` grows with every code change: a fix — the last digit, a new feature — the middle one.
- Notes are entered in three ProTracker octaves (C-1..B-3), in XM and S3M — in eight (C-0..B-7), in IT — in ten;
  channels — an even number from 4 to 32, up to 64 in IT. A file beyond these limits opens and saves without loss.
- Window tests are `#[gpui::test]` in `src/view/mod.rs`. Samples in them are empty so the test does not open an audio
  device.
- Shaders are compiled at launch (`runtime_shaders`): no Metal Toolchain in Xcode is needed.
- Documentation is in English; `README.ru.md` is the Russian copy of `README.md` and changes together with it.
