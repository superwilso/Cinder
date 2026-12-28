# Liked songs — the device ⇄ PC contract

*Added 2026-08-20 alongside the PC-side `likesync` tool (repo: `Sony sync`).*

*2026-10-01: the PC side is now [Flint](https://github.com/superwilso/flint) (`flint likes`, and the window's Likes & plays page), which replaced `likesync`. The contract below is unchanged. Flint's port of the key folding (`flint-core/src/likes.rs` `keys`) was compared table by table with `player/cinder-core/src/likes.rs` on that date and is identical — but nothing pins the two together yet ([`AUDIT_2026-10-01.md`](AUDIT_2026-10-01.md) F4).*

Cinder has had liked songs since 2026-07-27 (`cinder_liked.conf` + the Now Playing heart + the
Library's "Liked songs" row). What it did not have is a way for a like to arrive **from** the PC,
which is what a sync needs — the device is the only participant that cannot reach the network, so
every path between it, Last.fm and MusicBee has to be a file.

## The three files

| path | direction | format | written by |
|---|---|---|---|
| `/contents/cinder_liked.conf` | — | per like: its `object_id`, then `#`, file path, artist, title (tabs) | Cinder (the real store) |
| `/contents/cinder_loved.tsv` | device → PC | `artist \t title`, `#` header | Cinder, on every liked change |
| `/contents/cinder_liked_import.tsv` | PC → device | `artist \t title`, `# artist \t title…` header | `likesync` |

Object ids are rebuilt whenever the MTP database is, so they cannot cross the USB cable — hence
the two TSVs. For the same reason a like is found again by its `#` line's path, not its id
(`player/cinder-core/src/liked.rs`, 2026-12-21; ids alone lost 195 of 204 likes to one rebuild).
A like whose song is away stays in the list and in `cinder_loved.tsv`. `/contents` is the volume Windows mounts, so all three are readable and editable by
hand over USB-MSC, which matters for a list the owner curated by hand and cannot otherwise back up.

In both TSVs a line with a tab is a song unless it starts `# artist`, tab, `title`, the header. A `#` line
without a tab is a note, whatever it says. So an artist whose name starts with `#` (*#1 Dads*) needs no escaping. Names
hold no tabs or line breaks: the writer puts a space there, and leaves out a song without an artist or
a title.

## What Cinder does with the import

`player/cinder-core/src/likes.rs`, run right after the library is built (v0.5:
`player/cinder-app5/src/likes_import.rs`; v0.4: `cinder_db_open`):

1. read `/contents/cinder_liked_import.tsv`; absent → nothing happens (the normal boot);
2. **no `# artist \t title` header → ignore and leave it in place** (it is not ours);
3. **a row that is not an artist and a title → ignore the whole file and leave it in place**: the list
   replaces the one here, so a damaged one would unlike what it lost;
4. resolve each row against the library just built — artist+title normalised the same way the PC
   normalises (case, curly punctuation, `feat.` credits, re-issue suffixes such as
   `- Remastered 2009` / `(2021 Mix)`), then by primary artist, then by **album artist** (a
   featured-artist track is tagged to the guest: `Cleo Sol — Woman` on a Little Simz album);
5. **rows present but nothing resolved → ignore and leave it in place**, so the next boot retries
   (that shape means the library had not loaded, not that the list is empty);
6. otherwise **replace** the liked set with the resolved ids, rewrite `cinder_liked.conf` and the
   `cinder_loved.tsv` export, and rename the import to `…​.tsv.done` once both are saved. A like
   whose song is away is judged by the name it keeps, so taking the card out loses nothing.

`cinder_liked.conf` notes which import it holds (`#import`, then the file's path, time and a hash of its content) in the
same write as the likes. An import that could not be renamed is therefore not applied again, which
would undo every like made since; only the rename is tried again. Likewise if the list was saved and
the export was not: the import waits, and the PC stays additive-only until both are written. With an
import on each drive, only the one that was applied is renamed.

The likes are the lists of both drives together. While an import waits, a list without its note is left
out: its drive could not be written as the import was applied, so it still holds what that unliked.

**Replace, not merge**, because the import is the merged whole list, not a delta — a track missing
from it was deliberately unliked somewhere, and merging would make an unlike impossible to express.
An empty file *with* the header therefore means "everything was unliked" and is honoured; the PC
writes it atomically, so a zero-row file cannot be a torn write.

The rename is the signal back to the PC: while the file exists, Flint treats the device as
additive-only, because its export still shows the pre-push list. A Cinder build without this
feature never renames it, so an un-updated device keeps working — it just never gains hearts from
the PC, and Flint says so.

## What is NOT here

* The player does not send loves anywhere itself, even with Wi-Fi: the Audioscrobbler/1.1 log it
  keeps cannot express `track.love` (its rating column is `L` = *Listened* / `S` = *Skipped*, which
  is not a love). That is why loves cross as their own files rather than riding the scrobbler log.
* No liked-songs *playlist* written by the player. Flint can write `MUSIC/Liked Songs.m3u8` per
  volume (`flint likes --playlist`), which plays without a firmware change.

## Tests

`cargo test -p cinder-core --lib lik` (the format, the matching, the list and its notes) and
`cargo test -p cinder-app5 --lib likes_import` (whole imports: a damaged one, one that keeps its name,
one whose export fails, one on each drive).
