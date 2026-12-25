import { useEffect, useRef } from 'react';
import type { ApiAuthInput } from '../../../shared/github';
import { useApp } from '../../state/AppState';
import { SignInRequired } from '../SignInRequired';
import { Icon } from '../ui/Icon';

type Method = ApiAuthInput['method'];

interface Props {
  repoId: string;
  /** What the credential is used for, e.g. "run this workflow". */
  purpose: string;
  /** What a token needs, shown as a hint. */
  needs: string;
  onChange: (auth: ApiAuthInput | null, summary: string) => void;
  /** Methods to offer (default: all three). Account-wide operations cannot use a GitHub App. */
  methods?: Method[];
  /** Preselect what Security & access chose for this action. */
  action?: 'prMerge' | 'deploy';
}

/**
 * Authentication for one sensitive GitHub operation: always the repository's saved "Sign in as"
 * (Security & access). Nothing is chosen per operation; when it is not set, a link to set it up.
 */
export function ApiAuthPicker(props: Props) {
  const { repos } = useApp();
  const others = repos.find((r) => r.id === props.repoId)?.settings.signIn?.others;
  const cb = useRef(props.onChange);
  // Not set: nothing to run with until Security & access has a "Sign in as".
  useEffect(() => {
    if (!others) cb.current(null, '');
  }, [others]);
  cb.current = props.onChange;
  useEffect(() => {
    if (others) cb.current({ method: 'configured' }, others === 'app' ? 'Saved sign-in · GitHub App' : 'Saved sign-in · Account');
  }, [others]);
  if (others) return <div className="sia-saved">{others === 'app' ? <><Icon name="bot" size={14} /> GitHub App</> : <><Icon name="user" size={14} /> Account</>}</div>;
  return <SignInRequired />;
}
