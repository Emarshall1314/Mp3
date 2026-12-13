# Voice demo

Design: `docs/VOICE_AND_REPAIR.md`. Built step by step; each step adds its part here.

## Step 1–2: voice without AI (works offline)

On the **phone** (speech recognition is Android-only for now; the desktop takes typed commands).

1. Play something. Tap the large **microphone** in the dock (beside the player, above Search).
   The first time, allow the microphone. Coloured waves rise along the bottom and follow your
   voice, the words appear as you speak, and the music drops to a quarter of its volume.
   Listening ends within about a second of you stopping. No beeps when the mic opens or closes
   (music dips silent for a moment instead), and none after "didn't catch that".
   Say "play 50 Cent" (or any artist): only that artist, or real sound-alikes, are offered.
   Say "play a random album by" an artist with several albums, a few times: a different one
   of theirs each time, straight away.
   Say "play me some music from the 2000s", "play some rock and roll", "play some chill
   music", "play something upbeat", "play music to study to": each plays about an hour (open
   the queue: a couple of songs per album, many artists, no artist twice in a row), not every
   song that fits. "Play the song Rock n Roll" still plays the song.
   - Hold the power button instead: Settings → Voice → "Set up in Android settings", choose
     Cadenza as the Digital assistant app, and (Samsung) Settings → Advanced features → Side
     button → Press and hold → Digital assistant. Back in Cadenza the setting shows "✓ Cadenza
     is the phone's assistant". Close Cadenza, hold the power button: it opens listening.
     If not, open Settings → Voice → "What happened on the last presses": it should read
     "button pressed", "assistant activity started", "trampoline opened", "Cadenza brought to
     the front", "Cadenza told to listen", "page heard the button", "app started listening". The last line shown is
     where it stopped; nothing at all means Android never handed Cadenza the press.
     Also try it with another app open (Calendar) and with Cadenza already open. Voice typing
     in other apps (a keyboard's microphone) should still work as before.
   - For fully offline recognition the phone needs its offline language pack (Settings → System →
     Languages → On-device speech, or Google app → Settings → Voice → Offline speech recognition).
     Without one, Android may send the audio to Google; the error says so if it can't.
2. Say **"play Kind of Blue"** (any album you have). The waves vanish, it plays, and a voice says
   "Got it". Nothing is left on screen. (On the desktop, typed commands still show a toast with
   **Undo**.) Mumble or stay quiet: "Sorry, I didn't catch that".
3. Names that are hard to say: try an artist with accents, symbols or digits (Björk, Sigur Rós,
   AC/DC, Ke$ha, P!nk, 2Pac), "play led zeppelin four", "play the album nineteen eighty four". They should
   find the right thing.
4. Most names play straight away: **"play Back in Black"** plays the album (say "the song
   Back in Black" for the song). It only asks when it truly can't tell, e.g. two albums or songs
   with the same name by different artists that you play about as much: it asks aloud "Which
   one…?" and listens. Say **"the album"** ("the second one", "the Amy Winehouse one" and
   "the 1980 one" work too): "Got it", and it plays. The choices fill the screen, large and numbered ("number two" works too); tap one if you prefer.
   If the answer could still be either, it asks "Sorry, which one?" once. Answer before it
   finishes reading the choices: it stops and plays your pick.
   - With music playing, say "play" and pause before the name: it waits for the rest instead of
     answering "Already playing".
5. Transport: "pause", "resume", "next", "previous", "louder", "quieter", "volume 30",
   "mute", "shuffle on", "repeat this song", "repeat off". Volume changes say the new level.
6. "Add this to favourites", "rate this five stars" (favourites it; there are no star ratings),
   "play this album next", "add Kid A to the queue", "add this to <a playlist>" (Undo removes
   just what was added), "never play this in mixes".
7. "Sleep in 20 minutes" then "cancel the sleep timer"; "stop after this song", "stop after this
   album": playback stops at the right point.
8. Questions: "what's playing?", "what year is this?", "who produced this?", "what format is
   this?" (e.g. "FLAC, 24-bit / 96 kHz"): the answer is spoken. (**Settings → Voice → Speak
   replies** makes typed commands answer aloud too.)
9. Mixes: "start Wind Down", "steady tempo at 170 for 30 minutes", "make a common thread mix from
   this song".
10. **Settings → Voice → Other Names**: add "the gym one" for a playlist; "play the gym one".
11. Something it can't do: "order a pizza": it says so; nothing happens.

On the **desktop**: press `Ctrl+Shift+V` (or the microphone) and type any of the above.

## AI (optional)

1. **Settings → AI**: *Use AI* → *Cloud* → Anthropic; paste a key in the API key field (it goes
   to the system keychain); the model is filled in. Leave Voice ticked. **Check this model** runs
   the voice probes. Pick *No AI*: Voice and Repair both turn off; *Use AI* again brings the same
   choices back.
2. Loose requests now work: "play that album I listened to a lot last week", "play something
   blue I played recently", "put on some 90s jazz". The request log lists each request, what was
   sent (the words and up to 8 candidate names, never audio), tokens and cost.
3. Set the budget to 0: cloud requests stop; simple commands still work.
4. *Local AI on my network*: with Ollama running on another computer (started with
   `OLLAMA_HOST=0.0.0.0`), choose Ollama, type that computer's address (just `192.168.1.20` is
   enough) and a model you've pulled; nothing goes to the cloud. On the desktop, *On this device*
   does the same with Ollama or LM Studio on that computer. On the phone, *On this device* is
   greyed out and says why.

## Step 3: other devices

Needs two devices paired in Settings → Sync (see `docs/demos/M6.md`), both open, on the same Wi-Fi,
with the same songs (or song copying turned on).

1. On the phone, play an album. Say **"play this on the desktop"** (use the desktop's name as it
   appears in Settings → Sync). Within a few seconds the desktop plays the same queue from the
   same song and position, with a toast "Playing from <phone>"; the phone pauses.
2. Tap **Undo** on the phone: the desktop pauses and the phone carries on.
3. **"Pause the desktop"**, then **"resume the desktop"**: each takes effect there within a few
   seconds, each with Undo.
4. With the desktop closed: "pause the desktop" says it can't reach it; nothing else happens.

## Step 3: the wake word (phone)

1. Settings → Voice → **Wake word: "Hey Cadenza"**. Allow the microphone if asked. The first time a
   pill beside the microphone shows "Downloading NN%" (a 40 MB model, once), then "Hey Cadenza".
   Android's own green microphone dot appears too.
2. With music playing, say **"Hey Cadenza"**, wait for the voice sheet, then **"next"**. It skips;
   the pill comes back.
3. Say just "hey", or talk normally: nothing should happen. Note any false starts (with music
   loud, from the phone's speaker, it may miss the phrase or hear it wrongly: say how often).
4. Switch to another app: the green dot goes (it listens only while Cadenza is on screen). Come
   back: it listens again.
5. Tap the pill: "Wake word off", the pill and the dot go, and the setting is off.
6. Airplane mode, then turn it on again: it works (the model is already on the phone).

## Sharing keys between devices

1. On the desktop, add an AI key (Settings → AI). On both devices, Settings → Sync → tick
   **Share AI and AcoustID keys…**.
2. Within a sync round (or press Sync Now on the phone), Settings → AI → Use AI → Cloud → that
   service on the phone shows the key as Stored; voice's AI path works there without typing the key.
3. Untick it on one device: the next key you add elsewhere doesn't arrive.

