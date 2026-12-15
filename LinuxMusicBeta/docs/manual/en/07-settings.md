# Settings and shortcuts

Edit > Settings (Ctrl+,) holds the audio device, MIDI, appearance, language and shortcuts.

- Every shortcut can be changed: Settings > Shortcuts.
- The language applies after a restart.
- Light or dark theme, tooltips and cursor-following scroll are under Appearance.
- Full screen: F11.

## Anticipative processing

Under Settings > Audio, "Anticipative processing" (on by default) renders the tracks that are not armed, monitored or
played live a little ahead of the playhead, on other processor cores; the audio callback only sums the result. Heavy
projects then play without dropouts.

- "Anticipation" (50 to 1000 ms, default 200) is how far ahead they are rendered.
- Arming a track (or monitoring it, or connecting a MIDI input to it) makes it play in real time with the least
  latency. If that happens while the transport runs, its instrument restarts cold with a 10 ms fade-in: a note or a
  reverb tail that was sounding on it starts over. Arming while stopped has no such effect.
- A note played from the screen, or a parameter edited, on a track that is not armed is heard with the anticipation
  delay. Automation recorded on the timeline has no delay: it plays exactly when it always did.
- Play, stop and moving the playhead start a few milliseconds later (the time to prepare what was rendered ahead).
- Sources that run freely (the analog desk's hiss, an unsynced LFO, noise generators) do not depend on the timeline:
  after a seek or a stop the anticipated track is ahead in them by what it had already rendered. The music is the
  same; only the background hiss differs, around -110 dBFS.
- Off, everything plays as before, with a single audio engine.
