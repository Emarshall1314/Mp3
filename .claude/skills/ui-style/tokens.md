# Design tokens

## Where the tokens live

This app (Cadenza) is a Tauri app with a React + TypeScript interface in `ui/`. It already has a token system:

- **Tokens file:** `ui/src/theme/tokens.css`, the CSS custom properties for the first paint.
- **Theme engine:** `ui/src/theme/look.ts`, which sets the tokens on `<html>` from the chosen theme and look. Theme and look changes go through here.
- **Shared components:** `ui/src/components/`. Screens are in `ui/src/views/`.
- **Icons:** `lucide-react` (outline icons, which already match the direction).
- **Font:** Outfit (`@fontsource-variable/outfit`) is bundled and is the font of Aurora and Night. Inter stays bundled for the other themes.
- **Built-in themes:** Aurora (light) and Night (dark) are the defaults, in `BUILT_IN_THEMES` in `look.ts`. The older themes are still there.
- **Shared component library:** `ui/src/components/ui/` (Button, IconButton, Card, Chip, Segmented, EmptyState, ArtworkTile, StatTile), styled in `ui/src/components/ui/ui.css`.
- **Style guide screen:** `ui/src/views/StyleGuideView.tsx`, opened from Settings, Style guide. It shows every token and shared component, with an Aurora and Night preview.

**Keep the app's existing token names** (for example `--radius-s`, `--radius-m`, `--radius-l`, `--radius-pill`, `--color-text-secondary`, `--color-surface-glass`, `--blur-glass`, `--duration-fast`). The tables below describe the **roles and starting values** for the new look. Map them onto the existing names, and only add new tokens for roles that don't exist yet, such as mood colours, gradients, the glass edge and grain, following the same naming style.

Never hardcode values in components or `ui/src/main.css`. Every colour token needs a value for both themes, Aurora (light) and Night (dark).

## Colour

Starting values, picked to match `visual-direction.md`. Adjust them in the tokens file if needed, but keep the roles.

| Token                   | Aurora (light)           | Night (dark)             | Use for                                                     |
| ----------------------- | ------------------------ | ------------------------ | ----------------------------------------------------------- |
| `color-bg`              | `#F6F4FB`                | `#0B0D17`                | Base behind gradients                                       |
| `color-surface`         | `rgba(255,255,255,0.70)` | `rgba(255,255,255,0.06)` | Frosted cards, panels, sheets                               |
| `color-surface-solid`   | `#FFFFFF`                | `#161927`                | Fallback when transparency is reduced, and text-heavy areas |
| `color-surface-raised`  | `rgba(255,255,255,0.85)` | `rgba(255,255,255,0.10)` | Menus, dialogs, floating pills                              |
| `color-glass-edge`      | `rgba(255,255,255,0.80)` | `rgba(255,255,255,0.12)` | 1px highlight along the top edge of glass                   |
| `color-border`          | `#E7E2F1`                | `rgba(255,255,255,0.08)` | Rare dividers and input outlines                            |
| `color-text`            | `#1C1830`                | `#F2F1F8`                | Primary text                                                |
| `color-text-muted`      | `#6F6A86`                | `#A3A3B8`                | Secondary text, artist, duration                            |
| `color-accent`          | `#D63DC4`                | `#E45BD6`                | Main action, selected state, active control                 |
| `color-accent-contrast` | `#FFFFFF`                | `#FFFFFF`                | Icons and short labels on the accent                        |
| `color-accent-soft`     | `rgba(214,61,196,0.14)`  | `rgba(228,91,214,0.18)`  | Accent-tinted backgrounds, glows                            |
| `color-danger`          | `#D64545`                | `#FF6B6B`                | Errors, destructive actions                                 |
| `color-success`         | `#3E9B63`                | `#5FD08A`                | Confirmations                                               |

**Contrast checks for these values** (WCAG ratios, calculated):

- `color-text` passes easily everywhere: 15.8:1 in Aurora, 17.3:1 in Night, 11:1 on the lavender gradient.
- `color-text-muted` passes on plain backgrounds and surfaces (4.7:1 in Aurora, 7.8:1 in Night) but **fails on the pastel gradient (3.3:1)**. Put muted text on a frosted or solid surface, or use `color-text` when it sits directly on a gradient.
- White on the accent is 3.9:1 in Aurora and 3.1:1 in Night. That's fine for icons and large bold labels, but **not for small text**.
- The accent as text colour is 3.6:1 in Aurora, so don't use it for small text in light mode. In Night it's 6.2:1, which is fine.

### Mood colours

Soft pastels for tags, chart bars, sliders and mood playlists. Same in both themes.

| Token                    | Value     | Mood                  |
| ------------------------ | --------- | --------------------- |
| `color-mood-focus`       | `#A9CB6A` | Focus, energetic      |
| `color-mood-calm`        | `#9CC2EC` | Calm                  |
| `color-mood-stress`      | `#B9A3EC` | Stress, dreamy        |
| `color-mood-distraction` | `#F2A6D0` | Distraction, blissful |
| `color-mood-sunny`       | `#F2D45E` | Sunny                 |

### Gradients

| Token              | Value                                                                                            | Use for                                         |
| ------------------ | ------------------------------------------------------------------------------------------------ | ----------------------------------------------- |
| `gradient-aurora`  | Lavender `#D8C7FB` → pink `#F5C4E8` → sky `#C3DDF8`                                              | Aurora backgrounds and headers                  |
| `gradient-night`   | Navy `#0B0D17` with soft glows of indigo `#4B44D6`, blue `#2F7BFF` and a touch of pink `#FF6FB5` | Night backgrounds                               |
| `gradient-accent`  | `#F05BD8` → `#C23BE0`                                                                            | The main accent button, if a gradient is wanted |
| `gradient-artwork` | Built at runtime from 2–3 album art colours                                                      | Now-playing background and glow                 |

## Spacing

Use a single scale based on 4. Don't use values in between. In this app the token number is the multiple of 4px it stands for, and the Density setting scales them.

| Token      | Value |
| ---------- | ----- |
| `space-1`  | 4     |
| `space-2`  | 8     |
| `space-3`  | 12    |
| `space-4`  | 16    |
| `space-5`  | 20    |
| `space-6`  | 24    |
| `space-8`  | 32    |
| `space-12` | 48    |

Screen margins are `space-6` (24), or `space-5` (20) on small screens. Card padding is `space-4` to `space-6`.

## Typography

Typeface: **Outfit** (fallback: Plus Jakarta Sans, then the system sans).

| Token          | Size / line height | Weight | Use for                               |
| -------------- | ------------------ | ------ | ------------------------------------- |
| `text-display` | 32 / 38            | 600    | Greetings, big hero moments           |
| `text-title`   | 24 / 30            | 600    | Screen titles, now-playing song title |
| `text-heading` | 18 / 24            | 600    | Section headings                      |
| `text-body`    | 16 / 22            | 400    | Default text, song titles in lists    |
| `text-label`   | 14 / 18            | 500    | Buttons, chips, tabs                  |
| `text-caption` | 12 / 16            | 400    | Metadata, timestamps                  |

Headings use about −1% letter spacing. Use tabular numbers for times and durations.

## Shape, depth, effects and motion

| Token             | Value                                                                         | Use for                                      |
| ----------------- | ----------------------------------------------------------------------------- | -------------------------------------------- |
| `radius-sm`       | 12                                                                            | Small controls                               |
| `radius-md`       | 16                                                                            | Inputs, list rows                            |
| `radius-lg`       | 24                                                                            | Tiles, album art                             |
| `radius-xl`       | 28                                                                            | Cards, sheets, panels                        |
| `radius-full`     | 999                                                                           | Pills, chips, round buttons                  |
| `shadow-soft`     | `0 8px 24px` at 8% (violet-tinted `#5A3C96` in Aurora, black at 40% in Night) | Cards                                        |
| `shadow-float`    | `0 16px 40px` at 14% (same tints)                                             | Floating tab bar, mini player, accent button |
| `blur-glass`      | 24                                                                            | Background blur behind frosted surfaces      |
| `grain-opacity`   | 0.04                                                                          | Film grain over gradients                    |
| `motion-fast`     | 150 ms                                                                        | Presses, small state changes                 |
| `motion-normal`   | 250 ms                                                                        | Sheets, screen transitions                   |
| `motion-ambient`  | 8–12 s                                                                        | Slow drift of the now-playing gradient       |
| `easing-standard` | ease-out (cubic-bezier(0.2, 0.8, 0.2, 1))                                     | Default easing                               |
| `press-scale`     | 0.97                                                                          | Button press feedback                        |

Adjust these names to match the conventions of the app's framework, but keep one token per purpose.

## How the roles map onto this app's token names

| Role in the tables above                                          | Token in `tokens.css`                                                                            |
| ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| `color-surface` (frosted)                                         | `--color-surface-glass` (built from `--color-surface` and the Transparency setting)              |
| `color-surface-solid`, `color-surface-raised`, `color-glass-edge` | same names                                                                                       |
| `color-border`                                                    | `--color-separator`                                                                              |
| `color-text-muted`                                                | `--color-text-secondary`                                                                         |
| `color-accent-contrast`                                           | `--color-accent-text`                                                                            |
| `color-accent-soft`, `gradient-accent`                            | same names, derived from whatever accent is in use                                               |
| `color-danger`, `color-success`                                   | same names, plus `--color-warning`                                                               |
| `color-mood-*`                                                    | same names, plus `--color-mood-text` (ink that reads on every mood colour)                       |
| `gradient-aurora`, `gradient-night`                               | `--background-gradient` of the Aurora and Night themes                                           |
| `text-display`, `title`, `heading`, `body`, `label`, `caption`    | `--font-size-700`, `-500`, `-300`, `-200`, `-100`, `-75` (and `-400`, `-900` for rare cases)     |
| Weights                                                           | `--font-weight-regular`, `-medium`, `-semibold`, `-bold`                                         |
| `radius-sm`, `md`, `lg`, `xl`, `full`                             | `--radius-s`, `-m`, `-l`, `-xl`, `-pill`                                                         |
| `shadow-soft`, `shadow-float`                                     | same names, plus `--shadow-artwork`, `-menu`, `-control`, `-knob`, `-hero`                       |
| `grain-opacity`                                                   | same name, with `--grain-image` (an SVG noise tile)                                              |
| `motion-fast`, `normal`, `ambient`                                | `--duration-fast`, `-normal`, `-ambient` (and `-slow`, `-colour`)                                |
| `easing-standard`, `press-scale`                                  | `--ease-standard`, `--press-scale` (and `--ease-spring`)                                         |
| Over artwork and dialogs                                          | `--color-on-art`, `--color-on-art-secondary`, `--shadow-on-art`, `--color-scrim`, `--color-knob` |

Aurora's accent is `#B52FA5` rather than `#D63DC4`, so white labels on it reach 5.4:1. Its secondary text is `#5A5572`, which reaches 4.5:1 on the pastel gradient. Night's accent keeps `#E45BD6` with dark ink (`#1A0B1F`) on it instead of white.

## If the framework can't do an effect

Some UI frameworks (especially native Rust ones like egui or iced) can't easily blur what's behind a surface, draw smooth multi-colour gradients or add grain. If an effect isn't supported, keep the look as close as possible instead of dropping it:

- **No background blur:** use `color-surface-solid` at high opacity (about 85–92%) over the gradient, plus the light top edge. It still reads as frosted.
- **No smooth gradients:** use a pre-rendered gradient image (generated once per album, or bundled for the theme backgrounds).
- **No grain:** bake the grain into those gradient images.
- **Limited shadows:** use a slightly lighter or darker surface colour to separate layers instead.

Note any fallback you use in your summary, so it can be revisited later.
