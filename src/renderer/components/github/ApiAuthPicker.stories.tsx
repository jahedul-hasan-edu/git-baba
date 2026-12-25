import { expect, fn, waitFor } from 'storybook/test';
import { backend, inApp, signedInRepo } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { ApiAuthPicker } from './ApiAuthPicker';

const meta = preview.meta({
  component: ApiAuthPicker,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { repoId: signedInRepo.id, purpose: 'run this workflow', needs: 'Actions: write', onChange: fn() },
});

/** "Sign in as" is saved for the repository, so there is nothing to choose. */
export const SavedAccount = meta.story({
  beforeEach: () => backend({ 'repo:list': [signedInRepo] }),
  play: async ({ args, canvas }) => {
    await waitFor(() => expect(canvas.getByText('Account')).toBeVisible());
    await waitFor(() => expect(args.onChange).toHaveBeenCalledWith({ method: 'configured' }, 'Saved sign-in · Account'));
  },
});

export const SavedApp = meta.story({
  beforeEach: () => backend({ 'repo:list': [{ ...signedInRepo, settings: { ...signedInRepo.settings, signIn: { commit: 'account', others: 'app', appId: '4711' } } }] }),
});

export const NotSet = meta.story({
  play: async ({ args, canvas }) => {
    await expect(await canvas.findByRole('button', { name: 'Set up in Security & access' })).toBeEnabled();
    await waitFor(() => expect(args.onChange).toHaveBeenCalledWith(null, ''));
  },
});
