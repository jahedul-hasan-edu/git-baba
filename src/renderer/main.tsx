// First: under Tauri this defines window.gitGuardian before any module uses it.
import './services/bridge';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import { installSpotlight } from './services/spotlight';
import { applyTheme, getTheme } from './services/theme';
// Inter, bundled with the app (the CSP allows only local fonts); weights 100–900 in one variable file.
import '@fontsource-variable/inter/wght.css';
import './styles/tokens.css';
import './styles.css';
import './styles/ui.css';

// Before the first render, so there is no flash of the wrong theme.
applyTheme(getTheme());
installSpotlight();

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
