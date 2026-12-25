import { lazy, Suspense, useEffect, useRef } from 'react';
import { Loading } from './components/ui/Loading';
import { Modal } from './components/ui/Modal';
import { AppFooter } from './components/AppFooter';
import { AppHeader } from './components/AppHeader';
import { TerminalHost } from './components/terminal/TerminalHost';
import { GlobalErrorDialog } from './components/ErrorPanel';
import { RepoOpening, useRepoOpening } from './components/RepoOpening';
import { RepoSwitcher } from './components/RepoSwitcher';
import { AddAccountDialog } from './dialogs/AddAccountDialog';
import { TitleBar } from './components/TitleBar';
import { RepoView } from './pages/RepoView';
import { Toasts } from './components/ui/Toast';
import { WelcomePage } from './pages/WelcomePage';
import { AppStateProvider, useApp } from './state/AppState';
import { setPrefsRepo } from './services/repoPrefs';
import { Icon } from './components/ui/Icon';

// Screens load on demand (smaller start-up bundle).
const AccountCenter = lazy(() => import('./pages/account/AccountCenter').then((m) => ({ default: m.AccountCenter })));
const HelpPage = lazy(() => import('./pages/HelpPage').then((m) => ({ default: m.HelpPage })));
const OperationHistoryPage = lazy(() => import('./pages/OperationHistoryPage').then((m) => ({ default: m.OperationHistoryPage })));
const TokenPage = lazy(() => import('./pages/TokenPage').then((m) => ({ default: m.TokenPage })));

function Main() {
  const { view, activeRepo, openingRepoId, toasts, dismissToast, accountsOpen, setAccountsOpen, tokenOpen, setTokenOpen, session, activeAccount } = useApp();
  // Manage accounts is for a signed-in account: without one, the sign-in window opens instead.
  const signedIn = !!session?.active;
  // Signing out from inside Manage accounts closes it (rather than turning it into a sign-in prompt).
  const wasSignedIn = useRef(signedIn);
  useEffect(() => {
    if (wasSignedIn.current && !signedIn && accountsOpen) setAccountsOpen(false);
    wasSignedIn.current = signedIn;
  }, [signedIn, accountsOpen, setAccountsOpen]);
  const inRepo = view === 'repo' && !!activeRepo;
  const opening = useRepoOpening(inRepo && activeRepo.id === openingRepoId ? activeRepo.name : null, !inRepo);
  return (
    <div className={`shell ${opening.phase === 'hidden' ? '' : `opening-${opening.phase}`}`}>
      <TitleBar />
      <AppHeader />
      <div className="app">
        <RepoSwitcher />
        <main className="main">
<Suspense fallback={<div className="content"><Loading fill /></div>}>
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
        <Modal title="Manage accounts" icon={<Icon name="user" />} size="lg" flush onClose={() => setAccountsOpen(false)}>
          <div className="acct-modal">
            <Suspense fallback={<Loading fill />}>
              <AccountCenter />
            </Suspense>
          </div>
        </Modal>
      )}
      <GlobalErrorDialog />
      <Toasts items={toasts} onDismiss={dismissToast} />
      <RepoOpening {...opening} />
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
