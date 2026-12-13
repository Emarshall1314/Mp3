# CLAUDE.md

## UI and design

- For any UI work, follow the `ui-style` skill in `.claude/skills/ui-style/`.
- Never hardcode colours, font sizes, spacing, radii, shadows or timings. Use the design tokens in `ui/src/theme/tokens.css`, set through the theme engine in `ui/src/theme/look.ts`.
- Build screens from the shared components in `ui/src/components/` first. Only create a new component when nothing fits, and match the existing ones.
- Before building a new screen, look at similar existing screens in `ui/src/views/` and follow their patterns.
- After UI changes, run the skill's review checklist and fix anything that doesn't match.
