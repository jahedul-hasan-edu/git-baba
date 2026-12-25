import type { AccountProfile } from '../src/shared/github';
import { hoursAgo } from './backend';

const day = (i: number) => ({ date: hoursAgo(24 * (83 - i)).slice(0, 10), count: i % 5, level: (i % 5) as 0 | 1 | 2 | 3 | 4 });

/** The signed-in person on GitHub, with twelve weeks of contributions. */
export const profile: AccountProfile = {
  login: 'octo-dev',
  name: 'Octo Dev',
  avatarUrl: '',
  url: 'https://github.com/octo-dev',
  bio: 'Builds harbor.',
  company: 'Acme',
  location: 'Lisbon',
  blog: null,
  twitter: null,
  email: null,
  hireable: false,
  createdAt: hoursAgo(24 * 900),
  followers: 42,
  following: 17,
  ownedRepos: 23,
  starred: 118,
  organizations: [{ login: 'acme', avatarUrl: '' }],
  contributions: { year: 2026, total: 168, commits: 131, pullRequests: 22, reviews: 11, issues: 4, reposContributed: 6, weeks: Array.from({ length: 12 }, (_, w) => Array.from({ length: 7 }, (_, d) => day(w * 7 + d))), topRepos: [{ name: 'acme/harbor', count: 96 }], currentStreak: 3, longestStreak: 14, busiestDay: day(4) },
  years: [2026, 2025],
};
