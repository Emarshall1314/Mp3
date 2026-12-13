# Library Repair demo

Design: `docs/VOICE_AND_REPAIR.md`. Built step by step; each step adds its part here.

## The page (rebuilt 2026-12-13 for phones)

Everything is a rounded card or a pill button; nothing is pinned over the list, and on a phone it
is one column with the buttons below the text they act on, clear of the tabs and microphone.


- The header has **Check Library** (or **Check Again**) and **Settings**, which opens the online
  lookups, automatic options and style guide; they're hidden otherwise.
- The status card under the header always says what's happening: "Checking your library…",
  "Looking up on MusicBrainz: 12 of 300 albums · about 19 min left" (with **Stop**),
  "AI tidying text: 3 of 40 albums", "Writing to your files: 10 of 42 songs", "Checking your
  files…", then how it ended ("5 fixes applied and checked.", or "4 fixes applied; 1 fix didn't
  fully apply."). Its links sit on their own line: **Stop**, **Undo Last Write**, **Dismiss**.
- **Find More Fixes**: Look Up on MusicBrainz, Tidy Text with AI, Check Genres with AI (full
  width on a phone); each shows a check mark once done for every album.
- **Sure fixes are written automatically**, from every check (the scan, MusicBrainz), without
  ticking anything: "Checked 3 albums: 2 fixes to review; 4 sure fixes written automatically."
  Settings has **Write sure fixes automatically** (on) to make them wait for a decision too.
- Every other fix has **Approve** and **Disapprove**. Press either and the fix leaves the list
  straight away, the ones below moving up. Approved fixes are written at once (or right after
  the write in progress); disapproved ones go to **Disapproved** (Undo in the message, **Back to
  Review** there).
- Five lists, as pills that wrap: **To Review**, **Applied** (✓ applied to N songs, or "Writing
  to your files…"), **Didn't Apply** (applied to 2 of 3 songs, with what the file holds instead;
  **Try Again** or **Disapprove**), **Disapproved**, **Notes** (things to look at, with nothing
  to change).

To see Didn't Apply: apply a fix to an album, then quickly change one of its songs back with
another tagger before the check finishes (or apply to a read-only file).

## Step 4 (part 1): checks without the network

Use a **copy** of some music the first time.

1. Break a few things with the tag editor (Get Info…) or another tagger: put "01 - " in front of
   a song's title (with its track number 1), clear the album artist on a whole album, put
   "Artist feat. Someone" as the album artist of one song, change one song's year so the album
   splits in two, spell an artist without "The" on one song.
2. **Settings → Library Repair → Check Library** (or say "open repair"). The report groups
   findings by album: what's wrong, a badge (**Sure**, **Likely**, **Check**), where the new
   value comes from (another tag, the file name, the spelling used elsewhere, your style guide),
   and before → after for each field.
3. The Sure fixes are already being written (the edit history shows "Library Repair: N
   changes"), read back, and move to **Applied** (or **Didn't Apply**). **Approve** the Likely
   ones you agree with; each is written the same way.
4. **Undo Last Write** (or Undo in the toast or the edit history): every file goes back, except
   fields changed since, and those fixes return to To Review.
5. Clean names that look broken stay untouched: "99 Luftballons", "1979", "7 Seconds",
   Motörhead, The The.
6. Optional: in Settings, untick **Write sure fixes automatically**; the next check leaves Sure
   fixes in To Review with Approve and Disapprove like the rest.
7. Flags without a fix: no artwork, small artwork, repeated track numbers, two MusicBrainz
   releases in one album, a genre outside your list.

## Step 4 (part 2): MusicBrainz

1. In **Library Repair**, tick **Look albums up on MusicBrainz** (optionally a contact for
   MusicBrainz). **Check Library**, then **Look Up on MusicBrainz**: about 4 seconds an album,
   with progress and minutes left. **Stop** halfway; **Continue MusicBrainz** carries on from there
   (also after restarting Cadenza).
2. A clear match shows as **Matched online · Sure** with "MusicBrainz release <id>": titles,
   artists, date, label, catalogue number and ids, each before → after. Values already right
   aren't listed.
3. An album with several equally good releases (two pressings) says "Several MusicBrainz releases
   fit about as well: …" and changes nothing.
4. Apply and revert as before.

## Step 5: Repair with AI

1. In **Settings → AI**, choose *Use AI* → *Cloud*, a service and its key, keep Library Repair
   ticked, and run
   **Check this model** for Repair: both checks (bonus-track pick, abstain) should pass.
2. Find an album with two pressings that MusicBrainz can't tell apart from track lists alone
   (step 4, item 3). Tag one file with the barcode of one pressing, **Check Library** again and
   **Look Up on MusicBrainz**.
3. That album now shows a match whose reason starts "AI chose between 2 close releases: …",
   naming the barcode, with that pressing's values. The status line counts it as "chosen by AI".
4. Remove the barcode tag and look it up again: the AI should abstain and the flag stays.
5. **Settings → AI → Advanced → Request Log** shows the request: tags, file names, lengths, the candidates;
   no paths.

### Text tidy-up and the style guide

1. Open **Style Guide** on the Library Repair page: set a genre list ("Rock", "Jazz") and a
   mapping ("hip hop → Hip-Hop"), tick **Featured artists in the title** if you like that form.
   **Check Again**: genre findings follow the new list.
2. Give a song a title with doubled spaces: **Check Again** shows a sure **Text tidy-up**.
3. Give an album all-capitals or all-lower-case titles, or "ft" credits. **Tidy Text with AI**
   (needs an AI for Library Repair): a **Likely** tidy-up per album, not ticked, whose source
   says which model reformatted it. Every change keeps the same words; nothing added.
4. Tick, apply, revert as usual. Pressing the button again doesn't ask about albums already done.

### Cover Art Archive

1. With MusicBrainz lookups on, look up an album with no artwork that MusicBrainz knows: it gets
   **No artwork · Likely** with the cover shown, from "Cover Art Archive (release id)".
2. An album with a small cover (under the style guide's size) whose release has the same picture
   larger: **Small artwork · Sure**, ticked. Apply: the songs now carry the larger cover.
3. An album whose cover differs from the release's (a reissue sleeve): **Different cover online
   · Check**, no change.
4. The network needs coverartarchive.org and archive.org (where the images live).

### Needs Review inbox

1. Tick **Check new albums after each library scan**.
2. Copy an album with a problem (a broken character in an artist, a track number in a title)
   into a music folder. When the scan finishes a toast says "1 new album to review"; **Review**
   opens Library Repair with it under **Needs Review**.
3. **Review 1 New Album**: a report of just that album. Albums that were already in the library
   never show up there.

### More style guide choices

1. In **Style Guide**, untick **Version info in the title**. A song titled
   "01 - Song (Remastered 2011) [Bonus]" gets title "Song" and version "Remastered 2011, Bonus"
   on the next check (the track number goes too). Ticked again, "Song - Live" becomes
   "Song (Live)".
2. Tick **The year is the original release's**: songs whose original date differs from their
   date get the original year (sure). A MusicBrainz match proposes the first release date.
3. Tick **Sort "The Beatles" as "Beatles, The"**: songs without sort names get them (likely).
4. Tick **Title case** and add "iPhone" to **Keep these words as written**, then **Tidy Text
   with AI** on an album with lower-case words in its titles.

### AcoustID

1. Get an application key at acoustid.org (free). In Library Repair, with MusicBrainz on, tick
   **Also identify songs by their sound**, paste the key, **Save**: it shows "(saved)", never
   the key.
2. Strip the tags from a copy of an album MusicBrainz knows (or use one with poor tags) and
   **Look Up on MusicBrainz**: it should match from the songs' sound alone. Settings → AI →
   Advanced → Request Log doesn't show these (they aren't AI requests); nothing but fingerprints and
   lengths is sent.

### Classical

1. Pick a classical album whose titles read "Work: I. Movement" (or tag a copy that way, with
   the composer as just a surname). **Scan**: a "Work and movement" finding fills the work,
   movement number and name; the composer is left alone (no guessing from other albums). A
   pop song like "Interlude: 1. Night" is left alone.
2. Style guide: tick **titles hold only the movement**, scan again: titles become "I. Allegro…".
3. **Look Up on MusicBrainz** on a well-known recording: the match adds the composer and its
   sort name ("Beethoven, Ludwig van"). This is the only place composers come from, for any
   kind of music.

### Genres

1. Tag a copy of a Rammstein album "Rock" and a film score (say Danny Elfman's Spider-Man)
   "Pop". **Scan**: the score gets "Soundtrack, not “Pop”: the album title says it's a
   soundtrack" (likely) without going online.
2. **Look Up on MusicBrainz**: the Rammstein album gets "Metal, not “Rock”: MusicBrainz voters
   call this album and its artist industrial metal, neue deutsche härte, …" (sure); the score's
   finding comes again from MusicBrainz's "Soundtrack" type.
3. Retag one song "Industrial Metal" and look up again: that song is left alone.
4. Style guide: tick **Genre fixes name the specific genre**: the proposal becomes
   "Industrial Metal".
5. With a Repair AI set up, **Check Genres with AI**: albums MusicBrainz didn't place get a
   family (likely, unticked); the request log shows only album titles, artists and genres sent.
