import { expect, fn } from 'storybook/test';
import preview from '../../../.storybook/preview';
import { SecurityReportView } from './SecurityReportView';

const disclaimer = 'This check looks for known patterns. It does not prove that the code is safe.';

const meta = preview.meta({
  component: SecurityReportView,
  tags: ['ai-generated'],
  args: {
    onOpenFile: fn(),
    report: {
      status: 'REVIEW_REQUIRED',
      headline: '1 change runs code during install.',
      scannedFiles: 12,
      partial: false,
      flaggedFiles: ['package.json'],
      findings: [
        { file: 'package.json', ruleId: 'install-script', severity: 'high', title: 'New install script', reason: 'postinstall runs on every npm install.', line: 18, excerpt: '"postinstall": "node scripts/setup.js"', occurrences: 1 },
        { file: 'src/login/api.ts', ruleId: 'new-host', severity: 'medium', title: 'New address', reason: 'The code sends data to a host it did not use before.', line: 7, occurrences: 2 },
      ],
      disclaimer,
    },
  },
});

export const ReviewRequired = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(canvas.getByText('src/login/api.ts'));
    await expect(args.onOpenFile).toHaveBeenCalledWith('src/login/api.ts');
  },
});

export const NothingFound = meta.story({
  args: { report: { status: 'NO_ISSUES_DETECTED', headline: 'Nothing suspicious in this pull.', scannedFiles: 3, partial: false, flaggedFiles: [], findings: [], disclaimer } },
});
