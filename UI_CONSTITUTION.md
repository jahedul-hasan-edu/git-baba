# UI Engineering Constitution

These rules apply to every UI task in this repository. The approved design system is [DESIGN_SYSTEM.md](DESIGN_SYSTEM.md).

**How this project is set up**

- Styling is plain CSS with tokens. There is no Tailwind, and adding it needs approval. Where a rule below says "Tailwind", read "our tokens and shared classes".
- Tokens are in `src/renderer/styles/tokens.css`, shared parts in `src/renderer/components/ui/`, and their styles in `src/renderer/styles/ui.css`.
- `npm run check:ui` checks what a machine can check. Every build runs it first and stops when a rule is broken. See [What the build checks](#what-the-build-checks).

---

## 1. Primary objective

Maintain a consistent, predictable, reusable and professional UI/UX across the entire application.

The existing approved design system is the single source of truth. Your responsibility is to maintain and improve the implementation without introducing an unauthorized design language.

**Core principle: improve implementation, not invent design.**

These rules apply to all UI-related tasks, including:

- New feature development
- Existing feature modifications
- Bug fixes
- UI refactoring
- Component creation
- Component migration
- Visual improvements

## 2. Design system authority

The approved design system is authoritative.

Mandatory rules:

- Always use existing design tokens.
- Never invent new colors, typography, spacing, radius, shadows or visual styles.
- Never introduce new design tokens without approval.
- Never introduce a competing design system.
- Never change global theme definitions without approval.
- Preserve the existing visual identity.

If a required design token does not exist:

1. Search for an equivalent existing token.
2. Evaluate whether an existing component or style can satisfy the requirement.
3. If neither is sufficient, propose a new token.
4. Wait for approval before introducing it.

## 3. Reuse before creating

Before creating any UI component:

1. Search the existing component library.
2. Inspect similar components.
3. Identify existing variants.
4. Reuse or extend the existing implementation.

Mandatory rules:

- Never duplicate an existing component's functionality.
- Never create a separate component just to achieve a slightly different visual appearance.
- Prefer extending existing component variants.
- Keep shared components reusable.
- Avoid unnecessary abstractions.
- Never introduce another UI component library without approval.

## 4. Styling restrictions

Follow the existing Tailwind CSS configuration and design tokens.

Prohibited without explicit approval:

- Arbitrary Tailwind values such as `p-[17px]`, `gap-[13px]`, `w-[437px]`.
- Arbitrary hexadecimal colors.
- Arbitrary font sizes and line heights.
- Arbitrary border radiuses.
- One-off shadows.
- Unnecessary inline styling.
- Feature-specific overrides of shared component styles.
- Duplicate CSS definitions.

Use existing spacing, typography, color and layout utilities.

If an exception is necessary, explain why before introducing it.

## 5. Component standards

All shared components must maintain consistent:

- Dimensions
- Padding and spacing
- Typography
- Colors
- Borders and radius
- Alignment
- Hover states
- Focus states
- Active states
- Disabled states
- Loading states
- Error states

Use existing component variants instead of implementing independent styling.

## 6. Interaction standards

Follow established interaction patterns. Examples:

- **Dialog:** standard modal interactions.
- **AlertDialog:** destructive action confirmation.
- **Drawer:** contextual details and complex forms.
- **Dropdown:** contextual action menus.
- **Popover:** small contextual interactions.
- **Toast:** temporary user feedback.
- **Tooltip:** additional contextual information.

Never introduce a new interaction pattern when an approved existing pattern is appropriate.

Maintain keyboard accessibility, focus management and predictable dismissal behavior.

## 7. Layout standards

- Preserve the existing application shell.
- Maintain consistent sidebar and header dimensions.
- Follow existing page-container conventions.
- Use approved spacing tokens.
- Maintain consistent alignment between similar screens.
- Avoid unnecessary nested wrappers.
- Do not change global layout dimensions without approval.
- Respect desktop-specific interaction and window-size constraints.

## 8. Functionality preservation

UI modifications must not unnecessarily affect application functionality.

Never modify the following as part of UI-only work without explicit authorization:

- Business logic
- API contracts
- Rust backend communication
- Event handlers
- Application state management
- Data processing
- Authentication and authorization
- Existing navigation behavior

Preserve all existing functionality and user workflows.

## 9. Storybook requirements

Storybook is the component-level visual reference.

Mandatory rules:

- Maintain stories for all important shared components.
- Represent all approved component variants.
- Cover important interaction and visual states.
- Keep Storybook consistent with the actual application.
- Use deterministic mock data.
- Do not require the Rust backend to render isolated components.
- Update stories whenever component APIs or visual behavior change.
- Never remove stories simply to resolve visual test failures.

## 10. Visual regression requirements

After every meaningful visual change:

1. Run relevant Storybook stories.
2. Run visual regression tests.
3. Review changed screenshots.
4. Identify unintended visual differences.
5. Fix unintended regressions.
6. Obtain approval for intentional visual changes.
7. Update approved baselines only after review.

Never automatically approve visual changes.

A passing build does not mean the UI is visually correct. A passing visual regression test does not guarantee functional correctness.

## 11. No unauthorized redesign

Never independently:

- Redesign existing screens.
- Introduce new visual patterns.
- Change the application's visual identity.
- Replace established component structures based only on aesthetic preference.
- Introduce new colors or visual effects to make a screen look modern.
- Change global component dimensions.
- Apply inconsistent styling to individual features.

All improvements must follow the approved design system.

## 12. Change control

When a requirement cannot be implemented using the existing design system, **stop and report:**

1. What is missing?
2. Why are existing tokens or components insufficient?
3. What change do you recommend?
4. Which components and screens might be affected?
5. What are the possible visual consequences?

Wait for approval before introducing a new design convention.

Once approved:

- Update design system documentation.
- Update shared components if necessary.
- Update Storybook stories.
- Run visual regression tests.
- Document the change.

## 13. Implementation workflow

For every UI-related task, follow this sequence.

**Step 1: Inspect**

- Understand the existing component architecture.
- Inspect relevant shared components.
- Read the design system documentation.
- Inspect related Storybook stories.

**Step 2: Plan**

- Identify components that can be reused.
- Identify existing design tokens.
- Determine the minimum required changes.
- Identify potential regressions.

**Step 3: Implement**

- Reuse existing components.
- Follow existing design conventions.
- Avoid unnecessary refactoring.
- Preserve application functionality.

**Step 4: Verify**

- Run TypeScript checks.
- Run relevant tests.
- Run Storybook tests.
- Run visual regression tests.
- Inspect unintended changes.

**Step 5: Report**

Provide:

- Modified files.
- Components affected.
- Design tokens reused or changed.
- Tests executed.
- Visual regressions detected.
- Any outstanding issues.

## 14. Final decision rule

When choosing between two implementation approaches:

1. Prefer existing shared components over new components.
2. Prefer existing design tokens over hardcoded values.
3. Prefer existing interaction patterns over new patterns.
4. Prefer minimal changes over unnecessary refactoring.
5. Prefer consistency over personal aesthetic preference.
6. Prefer preserving functionality over simplifying implementation.

If a requirement conflicts with this constitution, do not silently override these rules. Ask for approval.

**Final principle: every new UI element must look and behave as though it has always belonged to this application.**

---

## What the build checks

The checks are in [tests/designSystem.test.ts](tests/designSystem.test.ts). Older code still breaks some rules, so those have a limit: the count may go down, never up. When it goes down, lower the limit too. Raising a limit needs approval.

| Section | The build stops when |
| --- | --- |
| 2 | A token is added, removed or changed without being in `tests/approvedTokens.txt`, a theme is defined outside `tokens.css`, or a token is used that doesn't exist |
| 3 | The interface imports a package that isn't approved, or there are more hand-written `<button>`s |
| 4 | There are more raw colours, font sizes, line heights, radii, spacings, one-off shadows, inline styles, `!important`s, restyled shared parts or repeated selectors, or any Tailwind |
| 5, 6 | A dialog isn't a `Modal`, the browser's own `alert`, `confirm` or `prompt` is used, or a loader other than Baba appears |
| 9 | A component has no stories, a story talks to the Rust backend or depends on chance or the clock, or there are fewer stories |
| All | This file is gone, or `AGENTS.md` no longer points to it |

The release build also runs the type check and every story, with its interaction and accessibility checks.

**A person has to check:** how a change looks (section 10: there are no approved screenshots to compare with yet), whether a pattern or redesign was approved (11, 12), and whether behaviour outside the interface changed (8).

To approve a token, add its line to `tests/approvedTokens.txt` in the same change, after the owner said yes.
