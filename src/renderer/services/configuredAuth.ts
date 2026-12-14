import type { AuthInput } from '../../shared/types';

/** The credential an operation runs with. Always the repository's pre-configured sign-in (Security & Access, or as set when it was added). */
export interface AuthSelection {
  input: AuthInput | null;
  /** Human description of the credential, without the secret. */
  summary: string;
}

export const CONFIGURED: AuthSelection = { input: { method: 'configured' }, summary: 'Configured sign-in' };
