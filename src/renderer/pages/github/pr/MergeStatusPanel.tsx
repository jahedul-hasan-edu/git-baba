import { useRef, useState } from 'react';
import type { GhRepoContext, MergeMethod, PrDetails } from '../../../../shared/github';
import { relTime } from '../../../components/github/common';
import { useGhCli } from './ghCli';
import { mergeVerdict } from './mergeVerdict';
import { prefGet, prefSet } from '../../../services/repoPrefs';
import { useTopLayer } from '../../../components/ui/useTopLayer';
import { Button, IconButton } from '../../../components/ui/Button';
import { Menu, MenuItem } from '../../../components/ui/Menu';
import { BabaMini } from '../../../components/ui/Baba';
import { Icon } from '../../../components/ui/Icon';

const METHOD_LABEL: Record<MergeMethod, string> = { merge: 'Merge', squash: 'Squash and merge', rebase: 'Rebase and merge' };
const METHOD_KEY = 'gb.prMergeMethod';

interface Props {
  repoId: string;
  pr: PrDetails;
  ctx: GhRepoContext;
  /** Names of the failing checks, when known. */
  failing: string[];
  rerunBusy: boolean;
  onRerun: () => void;
  onMerge: (method: MergeMethod) => void;
  onRefresh: () => void;
  onShowChecks: () => void;
}

/**
 * Sticky merge bar at the bottom of the pull request: one verdict line, Re-run when checks fail, and a split
 * button (method ▾ · merge). Merging goes through the pre-merge dialog, which re-checks the branch rules.
 */
export function MergeBar({ repoId, pr, ctx, failing, rerunBusy, onRerun, onMerge, onRefresh, onShowChecks }: Props) {
  const v = mergeVerdict(pr);
  const cli = useGhCli(repoId, pr.number, onRefresh);
  const methods = (['squash', 'merge', 'rebase'] as const).filter((m) => ctx.mergeMethods[m]);
  const [method, setMethodState] = useState<MergeMethod>(() => {
    const saved = prefGet(METHOD_KEY) as MergeMethod | null;
    return saved && methods.includes(saved as (typeof methods)[number]) ? saved : (methods[0] ?? 'merge');
  });
  const setMethod = (m: MergeMethod) => {
    setMethodState(m);
    prefSet(METHOD_KEY, m);
  };
  const [menu, setMenu] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  useTopLayer(menu, () => setMenu(false), box);

  const s = pr.checksSummary;
  if (pr.state !== 'OPEN') {
    return (
      <div className={`pdv-bar ${pr.state === 'MERGED' ? 'merged' : 'closed'}`}>
        <span className="pdv-bar-ico">{pr.state === 'MERGED' ? <Icon name="merge" size={14} /> : <Icon name="block" size={14} />}</span>
        <div className="grow">
          <strong>{pr.state === 'MERGED' ? 'Merged' : 'Closed'}</strong>
          <div className="small muted">
            {pr.state === 'MERGED'
              ? `${pr.mergedBy ?? 'Someone'} merged into ${pr.baseRefName} ${relTime(pr.mergedAt)}${pr.mergeCommitOid ? ` · ${pr.mergeCommitOid.slice(0, 7)}` : ''}`
              : `Closed ${relTime(pr.closedAt)} without merging`}
          </div>
        </div>
      </div>
    );
  }

  const blocked = v.tone !== 'ok';
  const title = v.tone === 'ok' ? 'Ready to merge' : pr.isDraft ? 'Draft' : s.failed || pr.mergeStateStatus === 'BLOCKED' ? 'Merging is blocked' : v.title;
  const sub = s.failed
    ? `${s.failed} failing check${s.failed === 1 ? '' : 's'}${failing.length ? ` · ${failing.slice(0, 2).join(', ')}${failing.length > 2 ? ` +${failing.length - 2}` : ''}` : ''}`
    : v.detail;

  return (
    <div className={`pdv-bar ${v.tone}`}>
      <span className="pdv-bar-ico">{v.icon ? <Icon name={v.icon} size={14} /> : <BabaMini />}</span>
      <button className="pdv-bar-text grow" onClick={s.total ? onShowChecks : undefined} title={v.detail}>
        <strong>{title}</strong>
        <span className="small muted ellipsis">{sub}</span>
      </button>
      {pr.isDraft && (
        <Button busy={cli.busy === 'ready'} disabled={!!cli.busy} onClick={() => void cli.run('ready', {}, 'Marked ready for review')}>
          Ready for review
        </Button>
      )}
      {s.failed > 0 && (
        <Button busy={rerunBusy} onClick={onRerun}>
          Re-run
        </Button>
      )}
      <div className="ui-split" ref={box}>
        <Button variant={blocked ? 'neutral' : 'main'} disabled={pr.isDraft} onClick={() => onMerge(method)} title={blocked ? `${v.title} — GitHub decides whether you may merge anyway` : 'Check the rules, sign in and confirm'}>
          {METHOD_LABEL[method]}
        </Button>
        {methods.length > 1 && (
          <IconButton variant={blocked ? 'neutral' : 'main'} size="md" className="ui-split-caret" label="Merge method" disabled={pr.isDraft} onClick={() => setMenu((o) => !o)} aria-haspopup="menu" aria-expanded={menu}>
            <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
              <path d="M2.5 3.8 5 6.3l2.5-2.5" />
            </svg>
          </IconButton>
        )}
        {menu && (
          <Menu up label="Merge method">
            {methods.map((m) => (
              <MenuItem
                key={m}
                checked={m === method}
                onClick={() => {
                  setMethod(m);
                  setMenu(false);
                }}
              >
                {METHOD_LABEL[m]}
              </MenuItem>
            ))}
          </Menu>
        )}
      </div>
    </div>
  );
}
