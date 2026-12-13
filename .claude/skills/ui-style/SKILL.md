---
name: ui-style
description: The design system and visual direction for this app. Use for any UI work in this project, including new screens, new or changed components, layout or styling changes, theming, and design or consistency reviews.
---

# UI style guide

This skill keeps every screen in the app looking like it belongs to the same product. Follow it for all UI work, even small changes.

## Before starting any UI work

1. Read [visual-direction.md](visual-direction.md). It describes the look and feel the app is aiming for.
2. Read [tokens.md](tokens.md). It says where the design tokens live in the code. Use only those values.
3. Look at the existing shared components and at one or two existing screens similar to the one you're building. Reuse what's there before creating anything new.
4. For a brand-new kind of screen or a larger redesign, open 2–3 of the most relevant images in `inspiration/`. [inspiration/README.md](inspiration/README.md) says what each one is for. Don't open every image for small changes.

## Rules

**Tokens only**

- Never hardcode colours, font sizes, font weights, spacing, border radius, shadows or animation timings. Use the tokens.
- If you need a value that doesn't exist, add a new token to the tokens file and mention it in your summary. Don't add a one-off inline value.

**Components first**

- Build screens from the shared components. Only create a new component when nothing existing fits.
- A new component must match the existing ones in spacing, radius, typography and states (default, pressed or hover, focused, disabled, loading).
- If two components do the same job, don't add a third. Suggest merging them instead.

**Consistent patterns**
Use the same pattern every time for:

- Screen headers and navigation
- Lists and list rows (including album art size and how text is truncated)
- Buttons: one primary action per screen, using the primary style
- Empty states, loading states and error messages
- Dialogs, sheets and toasts

**Words**

- Use sentence case for labels and buttons ("Add to playlist", not "Add To Playlist").
- Keep vocabulary consistent. Pick one term for each concept (for example, always "Playlist", never "Mix" in one place and "Playlist" in another).
- Error messages should say what went wrong and what to do next.

**Themes, glass and colour**

- Every screen must work in both themes, Aurora (light) and Night (dark).
- Frosted glass needs enough blur and opacity that text on it stays readable. When the system "reduce transparency" setting is on, switch glass to the solid surface token.
- Music screens take their colours from the album art. Fall back to the theme gradient when there's no art.
- Use the magenta accent for at most one or two elements per screen.

**Accessibility**

- Body text contrast of at least 4.5:1. Large text and icons at least 3:1. This applies on gradients and glass too: add frost, a scrim or a solid surface if needed.
- Touch targets of at least 44×44 pt (48×48 dp on Android).
- Visible focus states for keyboard or remote navigation.
- Don't rely on colour alone to show state. Add an icon, label or shape change.
- When the system "reduce motion" setting is on, turn off ambient animation and use simple fades.

## After finishing UI work

Go through [review-checklist.md](review-checklist.md) and fix anything that doesn't match before you finish. In your summary, list any new tokens or components you added and why.

## Files in this skill

- `visual-direction.md`: the mood, palette, typography, shapes and do's and don'ts, drawn from the inspiration images.
- `tokens.md`: where the tokens live in the code and what each one is for.
- `review-checklist.md`: the consistency check to run after UI changes.
- `inspiration/`: reference images, with an index in `inspiration/README.md`.
- `setup-prompt.md`: the one-time steps for applying this style to the app.
