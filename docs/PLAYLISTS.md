# Playlists you make on the device

*Added 2026-08-20. Cinder could browse and play Sony's playlists since 2026-07-26; it could not
make one. This is that half.*

## Why not write Sony's database

The MediaStore (`/db/MTPDB.dat`) holds playlists as container objects in a second object tree
(`analysis/H_mediastore/RE_findings.md`). Writing them would mean writing a database that

* is held open by Sony's own services while the player runs,
* is **rebuilt from scratch** whenever the library is rescanned, and
* **re-issues every `object_id`** when it is.

A playlist the owner curated by hand must survive all three. So Cinder keeps its own.

## The store

`/contents/cinder_playlists/*.m3u8` — one file per playlist, holding **file paths**, beside the
liked list at `/contents`, which is the volume Windows mounts.

```
#EXTM3U
#PLAYLIST:Late Night On The Bus      ← the display name, so it can hold anything a name can
#CINDER-EDITED:1790000000            ← changed on the player (see "Edited on the player")
#EXTIMG:/contents/Art/late-night.jpg ← the cover (optional) — see "Covers" below
#EXTINF:-1,Wunderhorse - Teal        ← "Artist - Title"; finds the song again if its file is renamed
/contents/MUSIC/Wunderhorse - Cub/06 - Wunderhorse - Teal.flac
#CINDER-GLUE                         ← the next song is glued to this one (see "Glue")
#EXTINF:-1,Wunderhorse - Leader of the Pack
/contents/MUSIC/Wunderhorse - Cub/07 - Wunderhorse - Leader of the Pack.flac
```

**Glue.** In the playlist editor, tap a song to glue it to the song above it (tap again to undo);
a bracket joins glued songs. Glued songs always play together, in that order, however the playlist
is shuffled — by songs, albums, artists or spread, from the playlist's Shuffle or from the shuffle
button while it plays. It applies only while that playlist is what is playing, and it is kept when
the player restarts in the middle of it. The playlist's page shows the same bracket. Other players
skip `#CINDER-GLUE` as a comment; Flint keeps it when it takes a playlist back, and a PC tool that
rewrites the file without it drops the glue.

Consequences, all deliberate:

* **A database rebuild cannot lose a playlist** — paths outlive object ids.
* **The PC can read and write them.** `.m3u8` is what `Sony sync` already handles, so a playlist
  made on the device opens in MusicBee, and one dropped into the folder shows up on the device.
* **It is NOT the music root.** The PC-side sync sweeps away playlists it did not plan for at
  the root of the volume it syncs — `/contents/MUSIC` for the old `sync.py`, and the drive root
  (`/contents`) for [Flint](https://github.com/superwilso/flint), which also sweeps every audio
  file it did not plan ([`AUDIT_2026-10-01.md`](AUDIT_2026-10-01.md) F1). This folder is out of
  both their ways; a playlist saved loose at `/contents` is not.
* **Ids are negative.** `playlists::id_for` hashes the file stem; MediaStore ids are positive, so
  the sign alone tells `Action::PlayPlaylist(id)` which side to resolve — no second channel, and
  `PlayPlaylist` / `ShufflePlaylist` work for both kinds unchanged.
* Every write is a temp file + rename. This volume is exFAT on flash that gets unplugged.

Code: `player/cinder-core/src/playlists.rs` (store), `user_playlist_rows` / `refresh_playlists`
(merge into the UI's list), `add_track_to_playlist` (object id → path, via the DB).

## Edited on the player

*Added 2026-10-04.* Every time the player writes a playlist — a track added or removed, a new
order, a rename, a cover — it stamps the file with `#CINDER-EDITED:<unix seconds>`. Any other m3u
reader skips the line as a comment.

* The Playlists tab shows an **EDITED** tag on a playlist that carries the stamp.
* A PC tool that takes the playlist back (Flint) should write the file without the line. The tag
  then goes, and comes back the next time the player changes the list.
* A playlist copied on from a PC has no stamp until it is changed on the player.

## Editing a playlist

*Added 2026-10-04 (design handoff 5b).* **EDIT**, top right of one of your playlists, opens the
editor:

| | |
|---|---|
| **Name** | Opens the keyboard on the name; saved when the keyboard's Done is pressed |
| **Cover** | Opens the cover picker (see "Covers"); saved when a cover is tapped |
| **≡** | Drag a row by its handle to move it. A hold anywhere on the row lifts it too |
| **×** | Removes the row at once |
| **UNDO** | In the "N TRACKS" label. Takes back the last move or removal, one step at a time |
| **DONE** | Writes the file, once |
| Back | Leaves without saving |

The track list is written once, at DONE; DONE with nothing changed writes nothing. Name and Cover
save on their own screens, as the page's RENAME always did.

**A track the library cannot find is never dropped by an edit.** The editor lists the members whose
files are in the library right now. A member on an SD card that is out is not listed, so it cannot
have been removed on purpose: it stays in the file, straight after the member it followed. The
same mapping fixed the page's own ×, which until now removed by row number and could take out the
wrong track when an unlisted member sat above it.

Sony's playlists have no EDIT. A smart playlist's EDIT opens its rules instead
([`TRACK_DATA.md`](TRACK_DATA.md)).

## Covers

*Added 2026-09-15.* Every playlist has a picture, and it costs almost nothing: the one it shows is
normally an album cover that is **already decoded and cached**, borrowed by id
(`PlaylistRow::cover_album_id`) rather than stored a second time. So a cover that arrives from the
background art builder appears on the playlist the same moment it appears on the album.

Three sources, most deliberate first (`playlists::Playlist::cover_source`):

| | source | set by |
|---|---|---|
| 1 | **`#EXTIMG:<path>`** in the `.m3u8` | the device, or a PC-side tool |
| 2 | **a picture beside the playlist file** — `Night Drives.m3u8` → `Night Drives.jpg` | dropping it there over USB-MSC |
| 3 | **the first member track's album art** | nobody — this is the automatic one |

`#EXTIMG:` may name **either a picture or a music file**. A music file means "use that track's
cover", which is how a cover is chosen on a device with no file browser: every candidate is already
a row in the playlist. `.jpg`, `.jpeg`, `.png` and `.bmp` are the picture extensions, which is
exactly what `art_load::decode` reads — listing anything else would put a file on screen that
silently never rendered.

**On the device:** tap the cover on a playlist's page, or **Cover** in the editor. The picker lists
**Automatic**, each album in the list once, and every picture in the `cinder_playlists` folder (up
to 64, by file name). A tap saves it (`#EXTIMG:`) and goes back. Sony's playlists have nowhere to
store a choice, so their cover is not a control — it is the automatic one and nothing else.

**From a PC:** copy pictures into `cinder_playlists` and pick one on the player, or name one after
the playlist (`Night Drives.jpg`) and it is the cover with nothing to pick. A picture beside the file
wins over Automatic, so to go back to Automatic, delete or rename that picture. A picture cover
is decoded once and cached like album art (`art_cache::store_image`), keyed by its path.

Every failure here is silent and falls back to the next source, and finally to the generated
gradient: a cover is decoration, and a missing one must never be why a list does not draw.

## On screen

The table below is v0.4's screens. v0.5 lays the same actions out differently.

| where | what |
|---|---|
| **Library ▸ Playlists** | a **NEW PLAYLIST** row between the shuffle band and the list — the only way in, so it is a full-width row. It slides away under the tabs with the band as the list scrolls down, and comes back the moment it scrolls up. Rows read "*n* tracks" — the "· YOURS" suffix was dropped 2026-09-15, because on a device where nearly every playlist is the owner's it was a word repeated down the whole list to say "normal". |
| **the playlist page** | a 64 px cover beside the name, then an edit bar (yours only): **+ TRACKS**, **RENAME**, **DELETE**. Rows only play: removing a song is the editor's job (EDIT), where it has UNDO and saves at DONE. The page's own × was too easy to hit by accident (removed 2026-11-16). |
| **the cover** (yours only) | opens the cover picker — see "Covers". It carries a hairline to say it is a control; Sony's does not, because on those it is not one. |
| **DELETE** | a yes/no modal (`confirm::Ask::DeletePlaylist`), so "delete the whole list" is never one tap. |
| **+ TRACKS** | the library in title order, one tap adds one track, ticks show what is already in. The screen stays open — building a playlist is a run of taps. |
| **Now Playing ▸ toolbar slot 3** | "add what is playing to a playlist" → pick a playlist, or make one and it lands in there. |

Sony's playlists show the same page **without** the edit bar: the flag is `PlaylistRow::user`, and
a row that offered controls which silently did nothing would be worse than not offering them.

**Sony's Bookmark Lists** (the ten lists Sony's own player keeps in `/cache/bookmark01.json` …
`bookmark10.json`) show the same way, when `sony_bookmarks` is on in `cinder_advanced.conf`: each
non-empty one is a row named as Sony names it ("Bookmark List 1"), to play, and none is ever
written (`playlists::sony_bookmarks`; every edit refuses a `read_only` list). The file holds an
object id from Sony's database and the path; only the path is kept, since a rescan re-issues ids.

## The keyboard

`player/cinder-ui/src/keyboard.rs` — the device's first text input. There is no d-pad and no
hardware keyboard, so it is a touch grid: 10 keys of 40 px across the panel's 436 px of usable
width (the first cut used 44 px keys and the outer two were drawn as `…` because the shared text
helpers clamp to the 22 px gutter), QWERTY plus a numbers/symbols page, sticky CAPS, DEL, SPACE,
DONE. Back cancels — the same "leave without applying" as everywhere else, so there is no second
cancel button competing with Done.

`key_rect` is the single source for the render and the hit test, which is the one class of bug
this UI has shipped before (`AUDIT_2026-07-26.md` §F6b). Tests cover every key being where it is
drawn, the gaps typing nothing, the editing rules, and — in `tests/ui_overflow.rs` — every label
fitting its key at all seven UI scales.

## Not there yet

* **No search in the track picker.** It lists the whole library in title order; on the reference
  device that is 3,945 rows behind a scrollbar. The keyboard now exists, so a filter is a small
  job, but it is not done.
* **No "add this album/artist"** — the picker is per track.
* **`likesync` does not read this folder yet.** The files are ordinary `.m3u8`, so importing them
  into MusicBee is a copy; nothing automates it.
