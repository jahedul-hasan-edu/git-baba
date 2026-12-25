import type { WorkflowJob, WorkflowRun } from '../src/shared/github';
import { hoursAgo } from './backend';

/** A finished run whose tests failed. */
export const run: WorkflowRun = { id: 7, name: 'CI', workflowId: 1, runNumber: 212, attempt: 1, event: 'push', branch: 'feature/login-form', sha: '4f2a91c07be1', status: 'completed', conclusion: 'failure', createdAt: hoursAgo(2.1), startedAt: hoursAgo(2.1), updatedAt: hoursAgo(2), durationMs: 360_000, actor: 'octo-dev', title: 'Validate the email field', url: 'https://github.com/acme/harbor/actions/runs/7' };

export const job: WorkflowJob = {
  id: 11,
  name: 'unit tests',
  status: 'completed',
  conclusion: 'failure',
  startedAt: hoursAgo(2.1),
  completedAt: hoursAgo(2),
  runnerName: 'GitHub Actions 4',
  labels: ['ubuntu-latest'],
  steps: [
    { number: 1, name: 'Set up job', status: 'completed', conclusion: 'success', startedAt: hoursAgo(2.1), completedAt: hoursAgo(2.09) },
    { number: 2, name: 'Run tests', status: 'completed', conclusion: 'failure', startedAt: hoursAgo(2.09), completedAt: hoursAgo(2) },
  ],
};

export const jobLogs = {
  text: 'Current runner version: 2.320.0\n> vitest run\n##[error]1 test failed: refuses an address without an @',
  truncated: false,
  steps: [
    { number: 1, name: 'Set up job', text: 'Current runner version: 2.320.0' },
    { number: 2, name: 'Run tests', text: '> vitest run\n##[error]1 test failed: refuses an address without an @' },
  ],
  source: 'archive' as const,
  note: null,
};
