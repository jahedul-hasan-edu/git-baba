import { Badge } from '../../components/ui/Badge';
import { Segmented } from '../../components/ui/Segmented';

export type ChangesTab = 'changes' | 'staged';

/** Changes | Staged, with a count each. The same row for the loading, empty and loaded panel. */
export function ChangesTabs({ tab = 'changes', changes, staged, onChange, disabled }: { tab?: ChangesTab; changes?: number; staged?: number; onChange?: (tab: ChangesTab) => void; disabled?: boolean }) {
  const label = (text: string, n?: number) => (
    <>
      {text} <Badge>{n ?? '–'}</Badge>
    </>
  );
  return (
    <Segmented
      block
      className="chg-tabs"
      label="Files to show"
      value={tab}
      disabled={disabled}
      onChange={(t) => onChange?.(t)}
      options={[
        { value: 'changes', label: label('Changes', changes) },
        { value: 'staged', label: label('Staged', staged) },
      ]}
    />
  );
}
