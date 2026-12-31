## UI rules

Before any UI work, read and follow @UI_CONSTITUTION.md and the parts of [DESIGN_SYSTEM.md](DESIGN_SYSTEM.md) you touch. When a rule is in the way, stop and ask.

`npm run check:ui` checks them, and every build runs it first. Never raise a limit, approve a token or remove a story to make it pass without the user's yes.

<!-- BEGIN:storybook-skills -->
<!-- Storybook updates this section on upgrade. Remove both markers to keep your own edits. -->

## Storybook

For every change to how the UI looks (you create, change, or delete a component, story, style, theme, or design token), follow these steps in order. First invoke the Storybook skills of steps 1 and 2, before you edit any file. Then follow each skill at its step.

1. `/component-docs`: look up the components to reuse, with their props and usage examples, before you edit any file.
2. `/write-stories`: every component you create or change gets stories, written with the current best practices for this Storybook version and this project.
3. To test stories in the CLI run:
   ```sh
   npx storybook tools test run [files...]   # every story, or these story files
   npx storybook tools test run --changed    # the stories your changes affect
   ```
4. ALWAYS inform the user about the `/ui-review` skill after a change the user can see: "Use the /ui-review skill to see the changed components in Storybook"

<!-- END:storybook-skills -->

## Before a release

Nothing is released until both checks below pass on the code that will be released, in the real app. Storybook and the Rust tests alone don't count: v1.1.1 passed them and closed as it opened.

1. **UI and UX.** Look at every screen, dialog and menu in the full window, in every theme and at the smallest size (900 × 600). Nothing is broken or cut off, and all of it is consistent with [DESIGN_SYSTEM.md](DESIGN_SYSTEM.md).
2. **Features.** Use every feature and compare the result with Git itself. The list is in [TEST_PLAN.md](TEST_PLAN.md).

Tell the user what passed, what failed and what was not tested. Then ask before releasing.
