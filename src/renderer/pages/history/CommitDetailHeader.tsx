import type { CommitDetails } from '../../../shared/types';
import { shortAgo } from '../../services/format';
import { Avatar } from '../../components/ui/Avatar';
import { Button, IconButton } from '../../components/ui/Button';
import { Icon } from '../../components/ui/Icon';

interface Props {
  details: CommitDetails;
  /** Position in the loaded list (0-based, -1 when not in it) and the list length. */
  index: number;
  total: number;
  onStep: (d: -1 | 1) => void;
  /** Workspace only: back to the working changes, with their count. */
  onBack?: () => void;
  dirty?: number;
  onCopySha: () => void;
  /** Everything that can be done with the commit, in a menu below the button. */
  onMenu?: (el: HTMLElement) => void;
  /** The rest of the commit: its description, branch, tags, parents and release. */
  onDetails: () => void;
}

/** The picked commit on top of its files: a bar to go back, to the commits beside it and to its actions, then what it is. */
export function CommitDetailHeader({ details, index, total, onStep, onBack, dirty = 0, onCopySha, onMenu, onDetails }: Props) {
  const place = index >= 0 ? ` · ${index + 1} of ${total}` : '';
  return (
    <div className="cdv">
      <div className="cdv-top">
        {onBack && (
          <IconButton round size="md" label={`Back to ${dirty ? `${dirty} working change${dirty === 1 ? '' : 's'}` : 'changes'} (Esc / W)`} onClick={onBack}>
            <Icon name="chevron-left" />
          </IconButton>
        )}
        <span className="spacer" />
        <IconButton round size="md" label={`Newer commit (↑)${place}`} disabled={index <= 0} onClick={() => onStep(-1)}>
          <Icon name="chevron-up" />
        </IconButton>
        <IconButton round size="md" label={`Older commit (↓)${place}`} disabled={index === -1 || index >= total - 1} onClick={() => onStep(1)}>
          <Icon name="chevron-down" />
        </IconButton>
        {onMenu && (
          <IconButton round size="md" label="Commit actions (Shift+F10)" aria-haspopup="menu" onClick={(e) => onMenu(e.currentTarget)}>
            <Icon name="dots" />
          </IconButton>
        )}
      </div>
      <div className="cdv-about">
        <h2>
          <button className="cdv-title" onClick={onDetails} title={`${details.subject}\nShow all details`}>
            <span>{details.subject}</span>
          </button>
        </h2>
        <div className="cdv-author">
          <Avatar name={details.author} />
          <span className="cdv-name ellipsis" title={details.email}>
            {details.author}
          </span>
          <span className="muted nowrap" title={new Date(details.date).toLocaleString()}>
            {shortAgo(details.date)}
          </span>
          <span className="spacer" />
          <Button variant="quiet" size="sm" className="cdv-sha" onClick={onCopySha} title="Copy full SHA (C)">
            {details.hash.slice(0, 7)}
            <Icon name="copy" />
          </Button>
        </div>
      </div>
    </div>
  );
}
