# Visual direction

Drawn from the images in `inspiration/`. This is the look to aim for everywhere in the app. Exact colours, sizes and effects are in `tokens.md`.

## Overall feel

**Soft, luminous, calm, tactile, modern.** Think layers of frosted glass floating over slow, dreamy colour. The music and album art set the mood, and the interface stays light and quiet around them.

The app has two themes that share one design language:

- **Aurora (light):** pastel gradients (lavender, pink, periwinkle, sky blue) behind white frosted cards. See images 04, 09, 10, 11, 12, 13.
- **Night (dark):** near-black navy with soft coloured glows (indigo, electric blue, a touch of pink) behind dark translucent panels. See images 01 (right), 02, 05, 06, 07.

## Colour

- **Backgrounds are gradients, not flat fills.** Use soft, blurry, multi-colour gradients (aurora-style). In Night, use a dark base with one or two soft glows rather than a full rainbow.
- **The now-playing screen takes its colours from the album art.** Pull 2–3 colours from the artwork and use them for the background gradient and glow (image 09).
- **Surfaces are frosted glass:** semi-transparent white in Aurora, semi-transparent white at very low opacity in Night, with a background blur and a faint light edge along the top.
- **One accent colour: magenta.** Use it for the main action on each screen (play, add), the selected state (the chosen day, the active toolbar button) and small highlights. Never more than one or two accent elements on screen at once (images 09, 10, 12, 13).
- **Mood colours** are soft pastels used for tags, chart bars, sliders and mood playlists: focus green, calm blue, stress lilac, distraction pink, sunny yellow (images 12, 13).
- **Text is deep violet-tinted ink in Aurora** and soft off-white in Night, never pure black or pure white.
- Exact starting values are in `tokens.md`.

## Typography

- **One typeface: a rounded geometric sans.** Use **Outfit** (free on Google Fonts). Plus Jakarta Sans is the fallback choice.
- **Few sizes, clear jumps.** Big friendly headings, quiet small labels, nothing in between.
- **Greetings and big moments use weight contrast,** e.g. "Good morning, **Ely**" with the name in a heavier weight (images 04, 05, 10).
- Headings use slightly tight letter spacing. Body text uses normal spacing.
- Track times and durations use tabular (fixed-width) numbers so they don't jitter while playing.

## Shape and depth

- **Very rounded.** Cards and sheets 28, tiles and album art 20–24, inputs 16, and buttons, chips, tabs and toolbars are full pills.
- **Pills everywhere:** filter chips, tags, the tab bar, the mini player, buttons and label bars on top of artwork (images 04, 09, 11).
- **Depth comes from soft shadows and glass, not borders.** Shadows are large, very blurred, low opacity and slightly tinted (violet in Aurora, black in Night). No hard or dark drop shadows.
- **Thin dividers are rare.** Group things with spacing and cards instead of lines.
- **Small circular "icon chips"** (an icon inside a frosted or white circle) for secondary actions and card icons (images 05, 10, 12).

## Texture and imagery

- **Subtle film grain** on gradient artwork and large gradient areas, around 3–5% opacity (images 03, 11). It keeps gradients from looking flat or banded.
- **Soft 3D blobs, orbs and blurred shapes** are the default artwork when an album has no art, for mood playlists and for empty states (images 03, 04, 05, 11).
- **Album art is a rounded square** with a soft shadow. Gradient placeholders when art is missing, never a grey box.

## Layout and density

- **Airy.** 20–24 screen margins, 16–24 padding inside cards, plenty of space between sections.
- **Big hero, quiet details.** Each screen has one dominant element (a greeting, the now-playing art, a featured card), and everything else is smaller and calmer.
- **Card grids** for playlists, albums and moods, sometimes mixing tile sizes (image 11).
- **Floating controls:** the tab bar and mini player float above content as frosted pills, with the main action as a raised magenta circle in the middle (images 09, 10).

## Signature components

- **Now playing:** a full-screen gradient from the album art, rounded art and title at the top, controls in a frosted glass panel at the bottom with thin progress and volume bars, and a pill toolbar of secondary actions (image 09).
- **Artwork tile with glass label:** gradient or artwork tile with a frosted pill label along the bottom (images 10, 11).
- **Day / segment picker:** a row of rounded cells where the selected one is filled with the accent (images 01, 12).
- **Stat tile:** a soft pastel card with a large number and a small white icon chip in the corner (image 12).
- **Now-playing pill:** a compact pill with round art, title and artist, and a magenta play button (image 13).
- **Mood slider:** a thin coloured track with a large white knob (image 13).

## Motion

- **Smooth and soft:** 200–300 ms, ease-out. Buttons shrink slightly when pressed (to about 97%).
- **Slow ambient motion on the now-playing background:** the gradient drifts gently, over several seconds.
- **Respect the system "reduce motion" setting:** turn off ambient drift and use simple fades.

## Icons

- **Outline icons, rounded ends, consistent stroke** (around 1.5–2 px). One icon set across the whole app.
- Icons often sit inside circular icon chips.

## Do

- Use soft gradients and frosted glass layers.
- Let album art drive the colour on music screens.
- Keep one magenta accent per screen.
- Use pills and big radii consistently.
- Leave generous space and give every screen one clear hero.
- Design every screen for both Aurora and Night.
- Add subtle grain to big gradients.

## Don't

- Don't use flat, harsh primary colours or pure black or white text.
- Don't use hard shadows, heavy borders or lots of divider lines.
- Don't use sharp or small corners.
- Don't put several competing accent colours on one screen.
- **Don't sacrifice readability for the look.** Several inspiration images put pale text on pastel or glass, which is hard to read. Keep the style but meet contrast: darken the text, add a stronger frost or a scrim behind it, or put text on a solid surface.
- Don't put glass over busy content without enough blur and opacity to keep text readable. Respect the system "reduce transparency" setting by switching glass to solid surfaces.
- Don't copy any inspiration image exactly, or use its logos, names or content.

## About image 08

Image 08 (warm terracotta bakery site and red editorial type) is an **outlier**. Don't use its palette or flat style. The only thing to borrow is its confidence with big, bold display type for rare hero moments.
