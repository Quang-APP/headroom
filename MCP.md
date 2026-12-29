# Headroom MCP (local, on demand)

Headroom 0.2.5 includes **headroom-mcp**, a standalone Rust Model Context Protocol server. It opens and edits the same versioned .headroom project format as the desktop app, and renders through the same offline native engine and DSP. It is not a service: no HTTP server, listening socket, audio device, GUI, microphone, file watcher, startup task, or automatic scanning. The MCP host launches the executable over stdin/stdout; its process waits without polling, starts rendering/media workers only on explicit requests, and exits when the host closes stdin. Hosts may start it at session launch rather than on the first call.

## Connect from Headroom (recommended)

1. Install Headroom and its companion executable from the same release. In Headroom, open **Settings → AI / MCP → Connect to AI**, or choose **Connect to AI** in the menu.
2. Explicitly choose the project folder the agent may read/write (or use the current project's folder). Optionally allow read-only access to your installed sound library. Select a local AI client.
3. **Test connection** launches the exact companion with the selected arguments, checks the MCP handshake and tool list, verifies access scope, and exits. It tests the server, not the client's own connection.
4. **Review configuration** shows the target file and change; only **Apply configuration** writes it. Existing settings are retained, a uniquely named backup is created before updates, and changes detected after review stop the write. Unrecognized existing Headroom entries, nonstandard JSON/JSONC or TOML layouts, symlinks, and unsafe paths require manual configuration. Open Configuration details to copy the displayed snippet and merge it rather than replacing the whole file.
5. Restart your local AI client and check its MCP tool list. The server remains on demand; the native settings page does not start a daemon or use any API key.

| Local client | Configuration target |
| --- | --- |
| Codex CLI/local app | `$CODEX_HOME/config.toml` or `~/.codex/config.toml` |
| Claude Desktop | Linux: `$XDG_CONFIG_HOME/Claude/claude_desktop_config.json` (default `~/.config/Claude/...`); Windows: `%APPDATA%/Claude/claude_desktop_config.json` |
| Cursor | `~/.cursor/mcp.json` |
| GitHub Copilot CLI | `$COPILOT_HOME/mcp-config.json` or `~/.copilot/mcp-config.json` |
| Other clients | Copy generic stdio JSON or command; follow your client's instructions. |

See the current configuration documentation for [Codex](https://learn.chatgpt.com/docs/extend/mcp?surface=cli), [Claude local servers](https://modelcontextprotocol.io/docs/2026-07-28/develop/connect-local-servers), [Cursor](https://cursor.com/guides/coding-agent-mcp), and [GitHub Copilot CLI](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-config-dir-reference). ChatGPT in a browser cannot launch an executable on your computer directly; use a compatible locally running client. For project-specific VS Code configuration, use the manual instructions in [VS Code MCP configuration](https://code.visualstudio.com/docs/agents/reference/mcp-configuration).

## Install and configure manually

Linux: download the latest verified package from GitHub Releases, extract it, and run the normal ./install.sh. It places both headroom and headroom-mcp in ~/.local/bin and leaves the existing sounds and projects intact. On Windows the MCP executable is beside headroom.exe. Updating/uninstalling while a Windows client owns the executable may require closing that client first.

Create or pick a dedicated folder for the projects the agent may access; do not give it your entire home directory. Your Headroom sound library is optional and read-only. Use absolute paths. No plugins are downloaded or installed by the MCP server.

For clients accepting a local MCP JSON configuration (including Claude Desktop), add:

~~~json
{
  "mcpServers": {
    "headroom": {
      "command": "/home/you/.local/bin/headroom-mcp",
      "args": [
        "--root", "/home/you/Music/Headroom",
        "--library", "/home/you/.local/share/headroom/library"
      ]
    }
  }
}
~~~

For Codex CLI:

~~~sh
codex mcp add headroom -- /home/you/.local/bin/headroom-mcp \
  --root /home/you/Music/Headroom \
  --library /home/you/.local/share/headroom/library
~~~

Windows JSON: use the installed absolute path and escape backslashes, e.g. "C:\\Users\\you\\AppData\\Local\\Programs\\Headroom\\headroom-mcp.exe". Pass your actual project folder as --root and optional library folder as --library (normally library beside headroom.exe). If a directory does not exist, create it first or omit the library argument. Multiple --root DIRECTORY arguments are supported. You may set --max-render-seconds N (1–600, default 120) to bound offline output and decoded media duration. The server starts no audio or file workers before an explicit media request.

~~~sh
headroom-mcp --version
headroom-mcp --help
cargo build --locked --release -p headroom-mcp  # build only the MCP binary
python tools/mcp_smoke.py target/release/headroom-mcp
~~~

The server supports MCP stdio lifecycle versions 2024-11-05, 2025-03-26, 2025-06-18 and 2025-11-25. It negotiates with the client, advertises only tools, and returns structured tool results for clients using the 2025-06-18 or later handshake. Older clients receive equivalent JSON text. Explicit audio preview returns MCP WAV audio content on supported protocol versions; clients may choose whether to listen to it.

## Recommended agent workflow

1. Call headroom_info to inspect authorized roots and capabilities. Use headroom_project_create or headroom_project_open to load a project in memory. Use project_inspect to inspect existing IDs and the current revision, avoiding guesses.
2. Use headroom_device_catalog to discover native instruments, effects, named knobs, their actual units and ranges, and built-in native presets. Use headroom_theory for scale and timing constants.
3. Send headroom_edit with the exact current revision and a list of operations. An operation returning an ID may declare an alias, usable instead of a numeric ID in later operations within that same transaction. The whole transaction commits in memory or none of it does. Use undo/redo to reverse complete transactions.
4. Call headroom_project_validate to detect missing/unauthorized paths, unknown devices, external plugins, silence risks and broken references. Inspect individual note lists, clips and automation points with pagination.
5. Call headroom_project_render with the revision and either a pattern ID or arrangement range. It uses the native engine, not a substitute synth. Omit path to analyze without creating a file. Review actual LUFS, sample peak, RMS, crest factor, stereo correlation, over-full-scale frames, silence detection, waveform, duration and frame count. Sample peak is not oversampled true peak; use margin below 0 dBFS. Set include_audio_preview=true to receive at most four seconds of stereo WAV for optional listening. For full preview or export, specify a new path (.wav, .flac, .ogg or .mp3).
6. Iterate until the result meets the requested quality. Save to a new .headroom file using headroom_project_save. Open that file in the desktop app to continue editing.

Example workflow for a simple **diagnostic tone**, not a song. Suppose project_create returns initial pattern ID 2 and revision 1. Query headroom_device_catalog before using a native device or its parameters.

~~~json
{
  "revision": 1,
  "edits": [
    {"op": "add_channel", "name": "Diagnostic tone", "kind": "wave", "alias": "tone"},
    {"op": "notes", "pattern": 2, "channel": "tone", "mode": "replace",
     "notes": [{"t": 0, "len": 960, "key": 69, "vel": 0.3}]},
    {"op": "place_clip", "kind": "pattern", "source": 2, "lane": 0, "t": 0}
  ]
}
~~~

Inspect the returned new revision (do not hardcode the next value); call render with that revision, sample_rate=48000, tail_seconds=0.5, optional path "diagnostic.wav". The output name must be new. Save to "diagnostic.headroom" when ready.

## Tools

| Tool | Purpose |
| --- | --- |
| headroom_info | Version, permissions, limits, capabilities |
| headroom_project_create / open / close | Start, load or close the in-memory project with unsaved-change protection |
| headroom_project_inspect | Summary, channels, patterns, notes, playlist clips, tracks/effects (separate paginated effect list), automation, lane settings, markers, MIDI |
| headroom_device_catalog | Built-in instruments, effects, parameter IDs/ranges and **actual app presets** |
| headroom_theory | Scale/chord vocabulary, pitch classes and tick units |
| headroom_edit | Typed transactional edits described below |
| headroom_undo / redo | One transaction at a time; revision checked |
| headroom_project_validate | Project integrity, media reference and renderability warnings |
| headroom_asset_inspect | Audio metadata, loudness/waveform, SF2 preset list |
| headroom_project_render | Native offline render, analysis, optional audio preview and file export |
| headroom_project_save | Atomically save a new file; explicit guarded overwrite of the originally opened file |

Edits are discoverable through the tool input schema. The supported operations include global tempo/signature/key/swing/song notes/loop settings, channels (native instruments, preset, sampler, arp, chord, pan/tuning/volume/humanization, track assignment), audio imports and source tempo/gain/pitch/reverse, patterns, note write/replace/delete/quantize/transpose/strum/velocity/length scaling, playlist clip placement/movement/trim/fades/split/unique/duplicate/remove, lanes and markers, mixer track volume/width/pan/solo/mute/output/send, native effects and wet/bypass/sidechain/order, device knob and preset edits, automation point/target edits, and MIDI CC mapping definitions.

Time is in integer ticks; PPQ=960 (quarter note), sixteenth=240. MIDI pitch 0–127. Note velocity 0.01–1. Mixer/channel volume values are linear gains, pan -1..1. Automation point value is normalized 0..1; bend -1..1 or 2 for jump. Device knobs use their native units, ranges and enumerated indexes from catalog. Omit a patch field to leave it unchanged. Existing object IDs are obtained from inspect. Note indices are zero-based in each pattern/channel's sorted note list; inspect again after an edit. Playlist lanes/slot position also use zero-based indexing. Native sample paths can be absolute within configured roots or library-relative "@/..." with --library; existing project "./..." paths resolve against original project directory. SF2: select "file.sf2#bank:preset" using asset_inspect. SFZ includes and samples are checked inside the authorized roots during render.

## Safety and limitations

- No direct control of a simultaneously running GUI: the MCP edits an independent in-memory project; the desktop editor can reopen a saved result. It never touches unsaved GUI changes. Default save-as refuses existing paths atomically. An overwrite of the file originally opened by this session is available only with overwrite_opened=true, and exact-byte conflict checks protect against already-observed external edits. Close the editor first: concurrent native GUI writes may race, and this is not a shared live-editing lock.
- Project files, outputs and media use canonical path checks against explicit roots (and optional read-only library). Symlink escapes and device/special files are refused. The roots are intentional local access grants, not an OS sandbox; do not place unrelated sensitive files there. Never expose this local stdio service over an unauthenticated network.
- Projects with external CLAP/VST3 plugins retain the opaque state unchanged but the server intentionally does not execute their code; native render fails explicitly rather than silently substituting silence. Use the Headroom GUI to render those projects. Hardware recording, real-time transport, plugin editor/scan/installation and raw device drivers stay in the GUI. Native SoundFonts/SFZ and ordinary audio clips are usable within configured paths and duration/size limits.
- Edits are in memory with bounded undo/redo. Exiting the client discards unsaved edits. Save explicitly. The server never enables a service, auto-starts, changes the desktop preferences, or touches files outside authorized roots.
- Asset inspection and imports scan decoder packets without retaining whole audio. Analysis-only native renders keep just a small working buffer plus an optional four-second preview; a private temporary PCM spool gives the exact 64-bin waveform and is removed when the request finishes (unlinked immediately on Unix). Exports still retain output for native encoding. Native DSP/sample caches and decoded sources can increase active RSS, but are not a background service. The `--max-decoded-mib` host argument (default 256, range 64–4096) limits the estimated cumulative retained/transformed source PCM per render; it is not a process RSS limit. Oversized sources are rejected rather than truncated or downsampled; increase the limit only when sufficient memory is available.
- A render has a frame/time limit. Long sessions/large media should use shorter ranges; very large project JSON (>64 MiB), media files (>128 MiB) and input messages (>4 MiB) are rejected. Cancellation notifications are handled and no partial destination is published.
- Use music and samples you have permission to use; the MCP server does not fetch material externally. The included tests synthesize a single diagnostic tone locally.

Protocol references: https://modelcontextprotocol.io/specification/2025-11-25/basic/transports and https://modelcontextprotocol.io/specification/2025-11-25/server/tools .
