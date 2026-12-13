# Artist pictures, Album of the Day and choosing several

## Artist pictures

An artist shows the cover of their latest album unless the owner chooses a picture (the
`artist_art` table, keyed by album artist name, case-insensitive). The Artist Picture dialog
(an artist's page → **Picture…**, an artist's right-click menu → **Change Picture…**, or several
chosen artists → **Change Picture…**) offers:

- **Search Online**: Deezer's artist search (`api.deezer.com/search/artist`, no key). Only
  artists with the same name are shown, most followed first (if none has it, the closest three,
  marked as other names), each as its picture and name only. Previews are fetched by the core and shown as data:
  URLs (the app's content security policy keeps remote images out of the page). Choosing one
  downloads the 1000 px picture into the artwork cache. Searching sends only the typed name.
- **Find Pictures for N Artists** (several chosen): each artist is looked up by name and gets the
  picture of the Deezer artist with the same name (`artist_key`: case, accents, "The" and
  punctuation aside), one at a time with progress and Stop; artists with no same-named match or a
  failed lookup are listed, never given a guess.
- **Their Covers / One Cover**: any of their album covers.
- **Your Image**: a file, imported into the artwork cache.
- **Use Latest Cover**: back to automatic.

Pictures stay in this device's library database; music files are not changed, and pictures don't
sync between devices yet.

## Album of the Day

Off until the owner turns it on (Home → **Turn On Album of the Day**). Then once a day, on first
opening Home, Cadenza picks one album the library doesn't have (`cadenza_repair::discover`):

1. **Seeds**: the four album artists played most in the last 28 days (weight 1–2 by plays), plus
   library artists drawn by chance from the 30 with the most albums (weight 0.3–1 by album count)
   up to eight. The draw changes daily, so it doesn't only follow the last few weeks.
2. **Candidates**: for each seed, Deezer's related artists (`/artist/{id}/related`, the artists
   its listeners also play). A candidate's score sums seed weight × closeness (its rank in that
   list), so artists close to several seeds rank higher. Artists in the library (as album or song
   artist), seeds, turned-down artists and artists with under 1,000 followers are left out.
3. **The day's choice**: one of the best twelve by chance weighted by √score, so the top artist is
   likelier but doesn't win every day. About one day in four goes **a step further out**: an
   artist related to the chosen candidate but not itself one step from the library ("A step
   further out: fans of OOMPH! play Schwarzer Engel, and OOMPH! is close to Rammstein.").
4. **The album**: the chosen artist's most followed studio album (record type "album", no live,
   remix, best-of, covers…), skipping albums the library has (title without "(Remastered…)" and
   the like) and anything suggested before.

The day and its "Another" count seed the chance, so a day's pick is stable. Picks are kept in
`discover.json` (two years) and never repeated. **Another** picks again; **Not for Me** also never
suggests that artist again. The reason shown is built from what actually led to the pick.
**Listen on YouTube** opens a YouTube search for "artist album full album" (the YouTube app on
Android, if installed); the opener may open only `https://www.youtube.com/*`. Earlier days are
listed under the card and open the same way. The card's buttons are Listen on YouTube and Not for
Me (the old Another button is gone; `another_album` remains in the core, used by Not for Me).

What's sent: the names of up to eight library artists, then Deezer artist ids, once a day.

## Choosing several

Songs, Albums and Artists can choose several: Ctrl/⌘-click adds or removes one, Shift-click adds
a run, Ctrl/⌘-A chooses all, Escape lets go; **Select** in the header makes taps choose (for
touch). A bar along the bottom says how many are chosen and acts on all of them:

- **Edit Info…** opens the tag editor on all their songs together (the existing multi-song editor:
  fields that differ show "Mixed" and are left alone unless typed in, so "these 10 albums → year
  2010" or "these 15 songs → producer X" is one edit, written as one undoable batch).
- **Play**, **Play Next**, **Add to Playlist…**, **Favourite**, **Move to Trash** (with Undo).
- Artists also have **Change Picture…** for all of them.

A chosen album or artist stands for the songs on its albums.
