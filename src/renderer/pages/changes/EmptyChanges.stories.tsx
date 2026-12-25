import { backend, inApp, repo, status } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { EmptyChanges } from './EmptyChanges';

const meta = preview.meta({
  component: EmptyChanges,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { repoId: repo.id, status },
  beforeEach: () => backend({ 'git:branches': [{ name: 'main', current: true, remote: false, oid: '81bd0e3', subject: 'Release 2.3' }] }),
});

export const Default = meta.story();
