# Library Repair demo

Design: `docs/VOICE_AND_REPAIR.md`. Built step by step; each step adds its part here.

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
3. Sure fixes are ticked; tick the Likely ones you agree with. **Apply N changes**: the files are
   written in the background (the edit history shows "Library Repair: N changes").
4. **Revert Last Run** (or Revert in the toast, or Undo in the edit history): every file goes
   back, except fields changed since.
5. Clean names that look broken stay untouched: "99 Luftballons", "1979", "7 Seconds",
   Motörhead, The The.
6. Optional: tick **Apply sure fixes automatically**; the next check applies Sure fixes itself
   (Likely and Check still wait).
7. Flags without a fix: no artwork, small artwork, repeated track numbers, two MusicBrainz
   releases in one album, a genre outside your list.
