import { Icon, type IconName } from '../../components/ui/Icon';

/** What happened to a file since the last commit. */
export type ChangeMark = 'added' | 'modified' | 'deleted' | 'renamed';

const MARKS: Record<ChangeMark, [IconName, string, string]> = {
  added: ['plus', 'add', 'New'],
  modified: ['dot', 'mod', 'Modified'],
  deleted: ['minus', 'del', 'Deleted'],
  renamed: ['forward', 'ren', 'Renamed'],
};

/** Stands before a changed file's name, in the colours of the Changes list. */
export function ChangeIcon({ mark }: { mark: ChangeMark }) {
  const [icon, tone, label] = MARKS[mark];
  return (
    <span className={`chg-kind ${tone}`} role="img" aria-label={label} title={label}>
      <Icon name={icon} size={12} filled={mark === 'modified'} />
    </span>
  );
}
