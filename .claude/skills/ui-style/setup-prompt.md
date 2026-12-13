# One-time setup

To start, tell Claude Code: **"Follow `.claude/skills/ui-style/setup-prompt.md`."**

---

This repository has a `ui-style` skill in `.claude/skills/ui-style/` to keep the app's UI consistent. Set it up for this project:

1. Read the whole skill, including `visual-direction.md`, `tokens.md` and the images in `inspiration/`.
2. Look at the existing theme system (`ui/src/theme/tokens.css`, `ui/src/theme/look.ts`) and the existing themes, looks and appearance settings. Then audit the current UI: list hardcoded colours, sizes, spacing, radii and shadows in `ui/src/main.css` and the components, and note where things are inconsistent.
3. Propose a plan before making big changes. Include:
   - How to add the Aurora (light) and Night (dark) look through the existing theme engine, ideally as the default, **without removing the existing themes and options**.
   - Which new tokens are needed (mood colours, gradients, glass edge, grain), using the app's existing naming style.
   - Whether to switch the font from Inter to Outfit.
   - Which components are duplicated or missing.
4. Once I approve the plan, make the changes one area at a time: tokens and look first, then shared components, then each screen.
5. Create a style guide screen that shows every token and component, and add its path to `tokens.md`.

Don't change any app behaviour, only how it looks. Keep the existing tests passing.
