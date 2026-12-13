# UI review checklist

Run through this after any UI change. Fix anything that fails before finishing.

## Tokens

- [ ] No hardcoded colours, sizes, spacing, radii, shadows or timings in the changed code
- [ ] Any new token is added to the tokens file and mentioned in the summary

## Components

- [ ] Built from existing shared components where possible
- [ ] Any new component matches existing ones (spacing, radius, type, states)
- [ ] All states handled: default, pressed or hover, focused, disabled, loading
- [ ] No near-duplicate of an existing component

## Consistency with the rest of the app

- [ ] Header, navigation and back behaviour match other screens
- [ ] Lists and rows match the existing list style (art size, text truncation, spacing)
- [ ] One clear primary action, using the primary button style
- [ ] Empty, loading and error states follow the shared patterns
- [ ] Wording uses sentence case and the app's usual terms

## Visual direction

- [ ] Matches the mood, colour use and density in visual-direction.md
- [ ] Accent colour used sparingly, as described there
- [ ] Follows the "Do" list and avoids everything on the "Don't" list

## Accessibility

- [ ] Text contrast at least 4.5:1 (3:1 for large text and icons)
- [ ] Touch targets at least 44×44 pt / 48×48 dp
- [ ] Focus states visible
- [ ] State isn't shown by colour alone

## Both themes (if the app has light and dark modes)

- [ ] Checked in both modes, with no unreadable or invisible elements
