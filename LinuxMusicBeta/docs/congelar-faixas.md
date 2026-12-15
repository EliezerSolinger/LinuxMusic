# Congelar faixas (track freeze)

REAPER-style freeze as a core feature: the CPU tool for heavy instruments (the physical-model bass, Zyn, analog
instruments). A frozen track plays an audio file instead of running its instrument; its nodes are not built, so it
costs no CPU and its tables are not in memory.

## 1. What is frozen

The track in this program is: the **note effects**, the **instrument** and/or the **audio items**, the track's own
**volume and mute** (its gain), and its **outputs** into the desk channels. The desk channel (its strip, its inserts,
fader, pan, sends) belongs to the desk and may be shared by several tracks, so it is not part of a track's freeze: it
stays live.

Freeze renders the track's outputs (every output of the track, in order, as the channels of one file) offline.

Points (`freeze.point`):

| point  | UI                       | what the file holds                                                  | while frozen                                  |
|--------|--------------------------|----------------------------------------------------------------------|-----------------------------------------------|
| `pre`  | "Pré-fader" (default)    | the track before its volume/mute (gain 1, not muted)                 | volume, mute and the desk (pan, sends) work   |
| `post` | "Pós-fader"              | the track as it sounds, with its volume, mute and volume automation  | volume is baked in: the knob is locked        |

The desk channel's inserts are not included in either: the freeze is of the track, and a channel can have more than one
track on it. (Freezing a channel's inserts when the track is alone on its channel is a later step: it needs the
channel's strip in the offline pass; see "Open" at the end.)

## 2. The data (`track.freeze`, track schema version 8)

```text
freeze: {                       absent = never frozen
  on:        bool               playing the render now (the instrument, note effects and items are not run)
  point:     "pre" | "post"
  render:    audio resource     the file (content-addressed: audio/<hash>.wav, a 32-bit float WAV/RF64, so the
                                frozen track is bit-identical to the live one; never lossy)
  start:     int                the timeline sample where the file begins (the first note/item of the track)
  frames:    int                the file's length
  channels:  int                the file's channels: the track's outputs, side by side
  hash:      text               a fingerprint of everything that decides the sound (see 4)
}
```

`on: false` with a `render` is "unfrozen, render kept": the instrument and the rest are as the user left them
(**the state is never touched by freezing**: not one byte of the instrument, the note effects, the items or the
automation is changed), and the file stays for undo and for a quick re-freeze.

## 3. Playing a frozen track (the compiler)

A frozen track (`on`, render present) compiles as an **audio track**: no instrument node, no note effect nodes, its MIDI
items are not read, and its audio items are replaced by one synthetic absolute-time item that plays the render at
`start`. Its outputs are fed from the file's channels in order. So:

- the instrument's processor is never built (the compiler asks for no build, the renderer holds no node), and what it
  held is freed when the program that had it is returned;
- a track whose render is not loaded yet is silent and "waiting" like any audio item: but the session commits a freeze
  only after the render is loaded, so a freeze never shows a half-loaded state or a gap;
- the track's volume and mute are live in `pre`, neutral in `post`.

Latency: the render is made with the track alone in the graph, so what the track's plugins report as latency is exactly
the offset of its output; the render drops that many frames at its start (and renders as many more at its end): the file
is on the timeline sample for sample. Played back it has no latency of its own, and the PDC of the rest aligns as usual.

## 4. The render

It is the export's deterministic offline render (docs: `lm-session/src/export.rs`): the same compiler, the same
block (512), every resource and build awaited before block 1, so the same tree gives the same file bit for bit, whatever
block size the live engine uses. A tap on the track's output nodes (`Environment::freeze_capture`) reads the signal
before anything else sums into it.

The tree that is rendered is a copy where only the track remains, routed straight to the master, `volume` 1 and not
muted (`pre`), not soloed, `freeze` off. Nothing else of the project can change the sound or its latency.

- Range: from the start of the track's first item to the end of its last, then the tail: the render continues until the
  output has been silent for 0.5 s (below -100 dBFS) or `FREEZE_TAIL_MAX` (20 s) has passed, whichever first.
- Instruments that are not deterministic live (random phases, noise) are seeded the way export seeds them (`seed` of the
  compiler), so the freeze is repeatable; the frozen track equals the offline render of the track, and the offline render
  is the reference that `lm-headless render` and the export use.
- Rate: the project's.
- Where it runs: a worker thread of the session (an operation, label `session.freezing`, target the track, progress
  0..1, cancellable). Audio of every other track keeps playing; nothing is held on the main thread.
- Disk: it is rendered into `audio/.freeze-<id>.tmp`, then imported as any audio (hash, peaks, `audio/<hash>.wav`); an
  identical render is reused. The disk is checked before (`io.import.disk_full` says how much is missing). A cancelled or
  failed freeze leaves nothing (no file, no change of the project).

## 5. Actions (all in the core: the GUI, the remote client, MIDI mapping and the external API use the same)

```text
track.freeze    { track: id, point?: "pre"|"post" }   freeze (a folder: each track inside it, see 6)
track.unfreeze  { track: id }                         back to the live instrument; the render is kept
track.freeze_cancel is the activity's cancel (the operation's), not an action of its own
```

- Freezing a track whose kept render is still current (`hash` equal, same point) does not render again: it turns `on`
  at once (re-freeze after unfreeze without edits).
- Freezing a stale one (the hash differs: the user unfroze, edited and froze again) renders again; the old render stays
  as a file (undo) until "clean unused" collects it.
- Each of freeze and unfreeze is **one** undo step: the document change is one transaction when the render is ready.
  Undo of a freeze goes back to unfrozen with the instrument as it was; redo is frozen again (the render is a resource
  kept in `audio/`).
- Read-only projects refuse it (`enabled`); an empty track (no items) is refused with `session.freeze.empty`.
- Armed tracks and tracks being recorded are refused (`session.freeze.armed`): freezing is for what is composed.
- The status tree tells the GUI what to draw: the activity (progress and cancel) is the generic one of every
  operation, and a track's `freeze` is in the document itself (the snowflake, the stale mark).

## 6. Folders

A folder makes no audio (it only groups), and the desk can mix its children separately, so "freeze the folder" **freezes
each child track** (not their sum): one operation, the children rendered one after the other (progress is the share of
the whole), committed in **one** transaction (one undo step). A folder's `track.unfreeze` unfreezes every child. The
children keep their own fader and sends, which is what the user mixes with. Freezing the sum of a folder would take
the desk's decisions out of the user's hands (the folder's channel and its inserts), so it is not offered.

## 7. Editing a frozen track

While `freeze.on` the document refuses (rule `frozen`, error `doc.track.frozen`, shown in pt-BR as "Faixa congelada:
descongele para editar"): changes to its items (create, move, remove, edit notes), its instrument and note effects (their
parameters and state), their automation and modulators, its tuning, keys and CC rack. Always allowed: name, colour,
`volume` and `mute` (in `pre`), solo, outputs and what they feed, record arm, sends and everything of the desk. The
rule is in the document, so no door (menu, gesture, paste, remote, MIDI) can edit a frozen track by accident.
The GUI shows the track's items greyed with a snowflake and "congelada", and does not offer the edits.

Unfreezing is the way to edit; after editing, freezing again finds the hash different (stale) and renders again. The
header shows "render desatualizado" (outdated) on an unfrozen track whose kept render no longer matches.

The **hash** is a BLAKE3 of the canonical text of: the track's instrument, note effects, items, automation, modulators,
transpose, tuning, keys, CC rack and base velocity, `channels`, `volume`/`mute` (for `post` only), the tempo map and
project rate, and the `point`. Not of its name, colour or outputs.

## 8. Save, reopen, remote

- Frozen state is in the document, so it is saved and reopened as it was (the render is a project resource in `audio/`;
  a missing render file makes the track show "arquivo da congelada não encontrado" and play silent, like any missing
  audio, with the usual "locate" notice; unfreezing always works).
- Thin client: everything runs in the server session; the GUI sends `track.freeze` / `track.unfreeze` and shows the
  generic activity and the document's `freeze` field it already receives.

## 9. Tests (lm-session `tests/freeze.rs`, lm-compile, lm-doc, lm-gui)

1. the frozen track's offline render equals the live track's render, sample for sample (a deterministic instrument,
   several block sizes, `pre` and `post`);
2. latency: a plugin that reports latency is compensated in the file;
3. the frozen compile has no instrument node, no build is asked, and the table's node count drops; unfreezing builds it
   again with the state untouched;
4. unfreeze restores the document exactly (the tree minus `freeze` is byte-equal to the one before), undo/redo are one
   step each;
5. edits of a frozen track are refused with `doc.track.frozen`; the allowed ones go through;
6. save and reopen keep it; a stale render is detected after an edit; re-freeze of a current one is instant;
7. progress, cancel (nothing left on disk or in the document), folders;
8. GUI: in-process scenario with shots (header snowflake, greyed items, progress) in `lm-gui/src/tests/`.

## Open (not in this step)

- Freezing a track together with the inserts of a channel that only it feeds ("com inserts do canal"): the heavy analog
  chains on a desk channel. It needs the channel's strip (rack segments, inserts, PDC) in the capture, the compiler
  replacing the whole channel path; it is designed as `point: "channel"` and not built.

## 10. Freezing with the desk channel's strip (`point: "channel"`)

The heavy analog chains of this program are on the desk channel (its rack and its inserts), not on the track. A
**channel freeze** renders the channel's signal after its strip, before its fader, with the tracks that feed it, and plays
that in place of all of them.

- Where it is kept: the channel node has `freeze` (same object as a track's; schema channel version 7), and every track
  that feeds it has a `freeze` of `point: "channel"` with the same render. The tracks' freeze is what the interface shows
  and what locks them; the channel's is what the compiler plays. One transaction sets them all; unfreezing any of them
  unfreezes the channel and all its feeders.
- Compile: a track with `point: "channel"` is not in the program at all (no instrument, no output node). The channel
  builds no rack stage and no insert before its fader; its source is a node playing the render, as wide as the strip's
  signal (mono unless `stereo`). The polarity switch, the fader, the pan, the sends, the mute and the solo, and the rest of
  the desk, are live.
- Render: a copy of the tree with the channel (straight to the master, no sends) and its feeders; the tap is on the strip's
  last node (`Environment::freeze_capture_channel`). The latency dropped from the start is the longest of the feeders'
  instruments plus the sum of the strip's nodes (rack and inserts), so the file is on the timeline sample for sample. The
  track volume of the feeders (and its lanes) is in the render: it is before the inserts, so it cannot stay live; their
  mute is the channel's now.
- What may be frozen: a channel that only tracks with one output each feed (no channel routed into it, no send into it,
  not an FX return), whose sends come from its signal and not from an insert's extra output. Otherwise a notice says why
  (`session.freeze.channel_inputs`, `channel_sends`, `channel_outputs`).
- Actions: `track.freeze { point: "channel" }` (the track must be alone on its channel, else `shared_channel`: use the
  channel's), `channel.freeze { channel }` (a channel with any number of tracks), `channel.unfreeze { channel }`,
  `track.unfreeze` on a track frozen with its channel.
- Locks (`doc.channel.frozen`): the rack and inserts (and their automation), the input controls (trim, mono, width and the
  stereo module's input switches). Open: the fader, pan, mute, solo, sends, output, name.
- Stale: judged on the channel's strip fields and the feeders' content; shown on the channel's tracks.

## 11. The interface

- Track menu: "Congelar faixa (pré-fader)", "Congelar faixa (pós-fader)", "Congelar o canal (com os inserts)" (the track
  alone on its channel: with the strip; on a shared channel: `channel.freeze`), "Descongelar faixa".
- Header: an icon-sized snowflake (cyan when frozen; yellow on an unfrozen track whose kept render is out of date, from
  the status tree's `freezeStale`); the words are in its tooltip. The items of a frozen track are drawn grey.
- A render kept by an unfrozen track is not loaded when the project opens: it loads when it is frozen again.

## Tests added by step 10-11

`lm-session/tests/freeze_channel.rs`: latency of an instrument and of a strip placed to the sample; the strip's nodes
absent from the program; a rack-only strip bit for bit; a shared channel; processors dropped (a counting instrument and
insert: alive 1, frozen 0, unfrozen 1). `tests/freeze.rs`: lazy render on open, stale in the status. `lm-remote/tests/
freeze.rs`: freeze, refusal and unfreeze through a `RemotePort`. `lm-doc`: the channel rule.
