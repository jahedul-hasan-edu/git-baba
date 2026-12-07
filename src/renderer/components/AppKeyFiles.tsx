import { useAppKeyFolder, type KeyFile } from '../services/appKeys';

/** The .pem files in the App key folder, to pick one. Handles no folder, a missing folder and an empty one. */
export function AppKeyFiles({ value, onPick }: { value: string | null; onPick: (f: KeyFile) => void }) {
  const { folder, files, exists, pick } = useAppKeyFolder();
  const state = !folder ? 'none' : !exists ? 'missing' : files && !files.length ? 'empty' : 'ok';
  return (
    <div className="akf">
      <div className="akf-head">
        <span aria-hidden>📁</span>
        <span className={`akf-path mono ellipsis ${state === 'missing' ? 'bad' : ''}`} title={folder ?? undefined}>
          {folder ?? 'No key folder'}
        </span>
        {state === 'missing' && <span className="akf-tag">not found</span>}
        <button type="button" className="akf-btn" onClick={() => void pick()}>
          {folder ? 'Change' : 'Choose folder'}
        </button>
      </div>
      {state === 'ok' && files && (
        <div className="akf-list" role="radiogroup" aria-label="Private keys">
          {files.map((f) => (
            <button key={f.path} type="button" role="radio" aria-checked={value === f.path} className={`akf-file ${value === f.path ? 'on' : ''}`} onClick={() => onPick(f)} title={f.path}>
              <span className="akf-dot" />
              <span className="mono ellipsis grow">{f.fileName}</span>
              {f.createdAt && (
                <span className="akf-date" title={new Date(f.createdAt).toLocaleString()}>
                  {new Date(f.createdAt).toLocaleString(undefined, { year: 'numeric', month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' })}
                </span>
              )}
            </button>
          ))}
        </div>
      )}
      {state === 'empty' && <div className="akf-empty">No .pem files in this folder</div>}
      {state === 'missing' && <div className="akf-empty">Folder moved or deleted — choose it again</div>}
    </div>
  );
}
