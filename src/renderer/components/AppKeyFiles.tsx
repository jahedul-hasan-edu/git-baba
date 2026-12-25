import { useAppKeyFolder, type KeyFile } from '../services/appKeys';
import { EmptyState } from './ui/EmptyState';
import { Badge } from './ui/Badge';
import { Icon } from './ui/Icon';

/** The .pem files in the App key folder, to pick one. Handles no folder, a missing folder and an empty one. */
export function AppKeyFiles({ value, onPick }: { value: string | null; onPick: (f: KeyFile) => void }) {
  const { folder, files, exists, pick } = useAppKeyFolder();
  const state = !folder ? 'none' : !exists ? 'missing' : files && !files.length ? 'empty' : 'ok';
  return (
    <div className="akf">
      <div className="akf-head">
        <span aria-hidden><Icon name="folder" size={14} /></span>
        <span className={`akf-path mono ellipsis ${state === 'missing' ? 'bad' : ''}`} title={folder ?? undefined}>
          {folder ?? 'No key folder'}
        </span>
        {state === 'missing' && <Badge tone="danger">not found</Badge>}
        <button type="button" className="akf-btn" onClick={() => void pick()}>
          {folder ? 'Change' : 'Choose folder'}
        </button>
      </div>
      {state === 'ok' && files && (
        <div className="akf-list" role="radiogroup" aria-label="Private keys">
          {files.map((f) => (
            <button key={f.path} type="button" role="radio" aria-checked={value === f.path} className={`akf-file ${value === f.path ? 'on' : ''}`} onClick={() => onPick(f)} title={f.path}>
              <span className="akf-dot" />
              <span className="mono ellipsis">{f.fileName}</span>
            </button>
          ))}
        </div>
      )}
      {state === 'empty' && <EmptyState small>No .pem files in this folder</EmptyState>}
      {state === 'missing' && <EmptyState small>Folder moved or deleted — choose it again</EmptyState>}
    </div>
  );
}
