# Headroom

A music studio for making whole songs, written in Rust: a rack of sounds with steps, a piano roll, a playlist, a mixer and automation. It comes with its own synths, samplers and effects, recorded instruments, and it opens CLAP and VST3 plugins. Linux and Windows. English and Vietnamese.

Hướng dẫn tiếng Việt cho người mới: [HUONG-DAN.md](HUONG-DAN.md)

## Build

You need Rust 1.95 or newer from https://rustup.rs. On Ubuntu or Zorin also: `sudo apt install build-essential pkg-config`.

```sh
cargo run --release -p headroom                       # start it
cargo test --workspace                                # the quick checks
cargo build --release -p headroom -p headroom-mcp     # build both executables
packaging/linux.sh ~/.local/share/headroom/library dist    # the package for Linux
```

The sounds are not in here, because they are big. The app finds them in `~/.local/share/headroom/library`, on Windows in `library` beside the program, or where `HEADROOM_LIBRARY` points. `tools/sounds` makes them again from the free recordings.

Project-relative media (for example `./Audio/voice.wav`) is resolved from the opened song's folder both in live playback and export. Opening another project with the same relative filename never reuses the previous project's recording. Save As preserves references to the same source assets, using a relative name if the asset lies within the destination project (or a library-relative name for installed library media), otherwise its original absolute path. It does not copy sound files; keep a project-relative `Audio` folder beside the song when moving or sharing a portable project. Missing media is marked with a warning and restored files are retried at bounded intervals. Replacing a sound with a different file never plays the previous source while the replacement loads.


For Windows, on Linux: `rustup target add x86_64-pc-windows-gnu`, `sudo apt install mingw-w64 nsis`, then see `packaging/windows.sh`. On Windows itself `cargo build --release` is enough.

## Local AI agent integration (MCP)

Headroom includes a separate, on-demand Rust stdio MCP server for native project editing, inspection, validation, and offline rendering. It does not run in the background or use an audio device when idle. Open **Settings → AI / MCP → Connect to AI** to select a local AI client, choose a project scope, test the real stdio connection, and review/apply its configuration. The native settings page never writes a client configuration without explicit approval. See [MCP.md](MCP.md) for setup, permission roots, workflow, tools, and limitations.

The UI design language and visual acceptance checklist are in [DESIGN.md](DESIGN.md).

## Longer checks

```sh
cargo run --release --example knobs                   # every knob of every device, low and high
cargo run --release --example monkey -- 7 5000 <library>   # random edits while it plays
cargo run --release --example heavy                   # 48 sounds and 144 effects at once
cargo run --release --example songs                   # writes the example songs
```

## Put it on GitHub

`./up.sh` (on Windows `up.cmd`) merges an update file if there is one, commits, and pushes to a private repository. It asks before each step.

## Where things are

| Folder | What it holds |
| --- | --- |
| `crates/dsp` | The instruments and effects, each with its table of knobs and their explanations |
| `crates/song` | What a song is; editing, undo, keys and chords |
| `crates/mcp` | On-demand local MCP server for AI-agent project workflows |
| `crates/engine` | The graph on the sound thread, sound cards, keyboards, files, export |
| `crates/rack` | Plugins from outside, each in a process of its own |
| `crates/desk` | File dialogs and thread priority |
| `app/src/ui` | The interface |
| `app/src/compare.rs` | Learning mode: hearing a knob low and high |
| `app/src/presets.txt` | The ready-made sounds, one line each |
| `app/src/vi.txt` | All Vietnamese texts |
| `tools` | The sound library, Airwindows as a plugin file, the list of licences |

The name is only in `app/src/lib.rs`, `app/Cargo.toml`, `app/win`, `packaging` and the two sound sources that show it to the system.

## Licence

GPL 3 or later, see [LICENSE](LICENSE). What it is made of: [LICENSES.md](LICENSES.md).
