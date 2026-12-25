import { useState } from 'react';
import { ErrorPanel } from '../components/ErrorPanel';
import { ConfirmDialog } from '../components/ui/ConfirmDialog';
import { useAsync } from '../hooks/useAsync';
import { call } from '../services/api';
import { useApp } from '../state/AppState';
import { SearchField } from '../components/ui/SearchField';
import { EmptyState } from '../components/ui/EmptyState';
import { Loading } from '../components/ui/Loading';

const CLS: Record<string, string> = { SUCCESS: 'ok', WARNING: 'warn', FAILED: 'danger', CANCELLED: '' };

export function OperationHistoryPage() {
  const { revision, bump } = useApp();
  const history = useAsync(() => call('history:list'), [revision]);
  const [filter, setFilter] = useState('');
  const [confirmClear, setConfirmClear] = useState(false);
  const entries = (history.data ?? []).filter((e) => !filter || `${e.repoName} ${e.operation} ${e.status} ${e.summary}`.toLowerCase().includes(filter.toLowerCase()));

  return (
    <div className="content">
      <div className="page">
        <div className="row mb">
          <h1 className="grow" style={{ margin: 0 }}>
            Operation history
          </h1>
          <SearchField value={filter} onChange={setFilter} label="Filter operations" placeholder="Filter…" />
          <button className="btn danger" onClick={() => setConfirmClear(true)} disabled={!history.data?.length}>
            Clear
          </button>
        </div>
        <p className="small muted">A local log of operations. It never contains credentials, private keys or tokens.</p>
        {history.error && <ErrorPanel error={history.error} />}
        {history.loading && !history.data && <Loading size="sm" />}
        <table className="list">
          <thead>
            <tr>
              <th>Time</th>
              <th>Repository</th>
              <th>Operation</th>
              <th>Status</th>
              <th>Details</th>
            </tr>
          </thead>
          <tbody>
            {entries.map((e) => (
              <tr key={e.id}>
                <td className="small" style={{ whiteSpace: 'nowrap' }}>
                  {new Date(e.at).toLocaleString([], { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' })}
                </td>
                <td className="small">{e.repoName ?? '—'}</td>
                <td>{e.operation}</td>
                <td>
                  <span className={`badge ${CLS[e.status]}`}>{e.status}</span>
                </td>
                <td className="small muted">{e.summary}</td>
              </tr>
            ))}
          </tbody>
        </table>
        {history.data?.length === 0 && <EmptyState>No operations yet.</EmptyState>}
      </div>
      {confirmClear && (
        <ConfirmDialog
          title="Clear operation history"
          explanation="Deletes the local operation log."
          impact="Repositories, files and commits are not affected."
          confirmLabel="Clear history"
          working="Clearing the history"
          onCancel={() => setConfirmClear(false)}
          onConfirm={async () => {
            await call('history:clear');
            setConfirmClear(false);
            bump();
          }}
        />
      )}
    </div>
  );
}
