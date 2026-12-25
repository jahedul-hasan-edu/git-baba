import { expect, fn, waitFor, within } from 'storybook/test';
import type { BranchChanges, FileDiff } from '../../../shared/types';
import { backend, pending, repo } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { CompareStudio } from './CompareStudio';

const diff: FileDiff = {
  oldPath: 'src/login/Form.tsx', newPath: 'src/login/Form.tsx', status: 'modified', binary: false, additions: 2, deletions: 1,
  hunks: [
    {
      header: '@@ -12,3 +12,4 @@', oldStart: 12, oldLines: 3, newStart: 12, newLines: 4,
      lines: [
        { type: 'context', content: 'const email = field.value;', oldLine: 12, newLine: 12 },
        { type: 'del', content: 'submit(email);', oldLine: 13 },
        { type: 'add', content: 'if (!isEmail(email)) return;', newLine: 13 },
        { type: 'add', content: 'submit(email);', newLine: 14 },
        { type: 'context', content: '}', oldLine: 14, newLine: 15 },
      ],
    },
  ],
};
const changes = (branch: string, base: string): BranchChanges => ({
  branch, base, mergeBase: '81bd0e3', ahead: 2, behind: 1, commits: [], files: [{ path: diff.newPath, status: 'modified', additions: 2, deletions: 1, binary: false }], additions: 2, deletions: 1, diffs: [diff],
});

const refs = { current: 'main', branches: ['main', 'feature/login-form', 'fix/tray-icon', 'develop'], remotes: ['origin/main'], tags: ['v2.3.0'] };

const meta = preview.meta({
  component: CompareStudio,
  tags: ['ai-generated'],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '560px' } } },
  args: { repoId: repo.id, initialSources: ['feature/login-form', 'fix/tray-icon'], initialTarget: 'main', onClose: fn() },
  beforeEach: () =>
    backend({
      'graph:refs': refs,
      'graph:branchChanges': ({ branch, base }) => changes(branch, base ?? 'main'),
    }),
});

export const Default = meta.story({
  play: async ({ canvasElement }) => {
    await waitFor(() => expect(canvasElement.ownerDocument.body).toHaveTextContent('1 behind'));
  },
});

export const NoSources = meta.story({ args: { initialSources: [] } });

/** A source's buttons show on hover, and also when the keyboard reaches them. */
export const SourceActionsByKeyboard = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const body = within(canvasElement.ownerDocument.body);
    const swap = await body.findByTitle('Make fix/tray-icon the target');
    // Opening moves the focus into the window first.
    await waitFor(() => expect(swap.ownerDocument.activeElement).toHaveAccessibleName('Compare'));
    swap.focus();
    await waitFor(() => expect(getComputedStyle(swap.parentElement!).opacity).toBe('1'));
    await userEvent.tab();
    await userEvent.keyboard('{Enter}');
    await waitFor(() => expect(body.queryByTitle('Make fix/tray-icon the target')).toBeNull());
  },
});

export const Comparing = meta.story({
  beforeEach: () => backend({ 'graph:refs': refs, 'graph:branchChanges': pending }),
  play: async ({ canvasElement }) => {
    await waitFor(() => expect(within(canvasElement.ownerDocument.body).getAllByText('comparing')).toHaveLength(2));
  },
});
