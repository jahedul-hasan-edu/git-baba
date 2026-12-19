import { lazy, Suspense, useEffect, useRef } from 'react';
import { Modal, Spinner } from './components/Modal';
import { AppFooter } from './components/AppFooter';
import { AppHeader } from './components/AppHeader';
import { TerminalHost } from './components/terminal/TerminalHost';
import { GlobalErrorDialog } from './components/ErrorPanel';
import { RepoSwitcher } from './components/RepoSwitcher';
import { AddAccountDialog } from './dialogs/AddAccountDialog';
import { TitleBar } from './components/TitleBar';
import { RepoView } from './pages/RepoView';
import { SNACK_ROOT_ID } from './components/Snack';
import { WelcomePage } from './pages/WelcomePage';
import { AppStateProvider, useApp } from './state/AppState';
import { setPrefsRepo } from './services/repoPrefs';

// Screens load on demand (smaller start-up bundle).
const AccountCenter = lazy(() => import('./pages/account/AccountCenter').then((m) => ({ default: m.AccountCenter })));
const HelpPage = lazy(() => import('./pages/HelpPage').then((m) => ({ default: m.HelpPage })));
const OperationHistoryPage = lazy(() => import('./pages/OperationHistoryPage').then((m) => ({ default: m.OperationHistoryPage })));
const TokenPage = lazy(() => import('./pages/TokenPage').then((m) => ({ default: m.TokenPage })));

function Main() {
  const { view, activeRepo, toasts, dismissToast, accountsOpen, setAccountsOpen, tokenOpen, setTokenOpen, session, activeAccount } = useApp();
  // Manage accounts is for a signed-in account: without one, the sign-in window opens instead.
  const signedIn = !!session?.active;
  // Signing out from inside Manage accounts closes it (rather than turning it into a sign-in prompt).
  const wasSignedIn = useRef(signedIn);
  useEffect(() => {
    if (wasSignedIn.current && !signedIn && accountsOpen) setAccountsOpen(false);
    wasSignedIn.current = signedIn;
  }, [signedIn, accountsOpen, setAccountsOpen]);
  return (
    <div className="shell">
      <TitleBar />
      <AppHeader />
      <div className="app">
        <RepoSwitcher />
        <main className="main">
<Suspense fallback={<div className="content"><Spinner label="Loading…" /></div>}>
          {view === 'repo' && activeRepo && (setPrefsRepo(activeRepo.id), <RepoView key={activeRepo.id} />)}
          {(view === 'welcome' || (view === 'repo' && !activeRepo)) && <WelcomePage />}
          {view === 'history' && <OperationHistoryPage />}
          {view === 'help' && <HelpPage />}
</Suspense>
        </main>
      </div>
      <TerminalHost />
      <AppFooter />
      {tokenOpen && (
        <Suspense fallback={null}>
          <TokenPage onClose={() => setTokenOpen(false)} />
        </Suspense>
      )}
      {accountsOpen && !signedIn && <AddAccountDialog account={activeAccount ?? undefined} onClose={() => setAccountsOpen(false)} />}
      {accountsOpen && signedIn && (
        <Modal title="Manage accounts" icon="👤" size="wide" onClose={() => setAccountsOpen(false)}>
          <div className="acct-modal">
            <Suspense fallback={<Spinner label="Loading…" />}>
              <AccountCenter />
            </Suspense>
          </div>
        </Modal>
      )}
      <GlobalErrorDialog />
      <div className="toasts">
        <div id={SNACK_ROOT_ID} className="snack-root" />
        {toasts.map((t) => (
          <div key={t.id} className={`toast ${t.kind === 'progress' ? 'working' : t.kind}`} role="status">
            <span className="toast-ico" aria-hidden>
              {t.kind === 'success' ? '✓' : t.kind === 'warning' ? '!' : t.kind === 'progress' ? '' : 'i'}
            </span>
            <span className="toast-text">{t.text}</span>
            {t.action && (
              <button
                className="toast-act"
                onClick={() => {
                  t.action!.run();
                  dismissToast(t.id);
                }}
              >
                {t.action.label}
              </button>
            )}
          </div>
        ))}
      </div>
    </div>
  );
}

export function App() {
  return (
    <AppStateProvider>
      <Main />
    </AppStateProvider>
  );
}
