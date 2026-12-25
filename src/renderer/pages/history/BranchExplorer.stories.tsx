import { expect, fn, waitFor } from 'storybook/test';
import type { GraphCommit } from '../../../shared/types';
import { hoursAgo } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { BranchExplorer } from './BranchExplorer';

const make = (hash: string, parents: string[], subject: string, h: number, refs: string[] = []): GraphCommit => ({
  hash: hash.repeat(5), shortHash: hash, parents: parents.map((p) => p.repeat(5)), author: 'Sam Lee', email: 'sam@example.com', date: hoursAgo(h), subject, refs,
});
const commits = [
  make('4f2a91c', ['7de01b2'], 'Validate the email field', 2, ['HEAD -> feature/login-form']),
  make('7de01b2', ['81bd0e3'], 'Add the login form', 6),
  make('c07be14', ['a93f5d0'], 'Redraw the tray icon', 20, ['fix/tray-icon']),
  make('81bd0e3', ['a93f5d0'], 'Release 2.3', 30, ['main', 'origin/main', 'tag: v2.3.0']),
  make('a93f5d0', [], 'Update the schedule view', 52),
];

const meta = preview.meta({
  component: BranchExplorer,
  tags: ['ai-generated'],
  parameters: { layout: 'fullscreen' },
  args: {
    commits, headOid: commits[0].hash, headBranch: 'feature/login-form', mainRef: 'origin/main', selected: commits[0].hash, hasMore: false, loading: false, find: '', findStep: { n: 0, back: false }, hidden: new Set<string>(), solo: null,
    onSelect: fn(), onMenu: fn(), onLoadMore: fn(), onSwitch: fn(), onLanes: fn(), onInfo: fn(),
  },
});

export const Default = meta.story();

/** Lane buttons show on hover, and also when the keyboard reaches them. */
export const LaneActionsByKeyboard = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    const [solo] = await canvas.findAllByTitle('Show only this branch (and main)');
    solo.focus();
    await waitFor(() => expect(getComputedStyle(solo.parentElement!).opacity).toBe('1'));
    await userEvent.keyboard('{Enter}');
    await expect(args.onLanes).toHaveBeenCalled();
  },
});
