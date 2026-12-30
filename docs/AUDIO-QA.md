# Headroom audio reliability QA

The CI suite runs lossless/codec stream round-trips, cancellation after MCP queue saturation, revision-safe project saves, missing media/plugin rejection, cycle validation, tempo override parity, and audio event/recording pressure tests. Linux CI also captures the native editor at normal and compact sizes in English and Vietnamese, including the async audio import and export/settings dialogs.

For a real device acceptance test (not equivalent to CI):

1. Open a disposable copy of a project containing vocals and several built-in tracks. Play, seek and loop; audition the same WAV export.
2. Test 128, 256 and 512 frames with requested vs negotiated device period visible. Compare late blocks during at least one minute of playback, including an external-plugin chain.
3. Hover the CPU meter to inspect plugin misses, command/MIDI losses and input drops. A clean calibration must also have zero plugin misses. Check the session continues to sound clean while browsing and importing a long recording.
4. Record a short MIDI passage while selecting a different rack channel and pattern before releasing the key; the note belongs to the original destination.
5. Save, modify the same disposable project through MCP, then attempt editor save; the editor must reject the stale revision without overwriting. Save As a new filename, reopen and verify.
6. Export each codec and stems. Cancel midway and repeat to a new name; no partial file or tracks folder should be published, and neither export should clobber an existing file.

A passing software test does not prove zero hardware underruns on PipeWire, ALSA or WASAPI; the test above must be performed on the actual device.
