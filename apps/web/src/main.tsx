import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
// LIDS Token 与共享外壳样式的唯一来源（DEC-0010、WEB-REACT-001 §4.5 / R4）：直接引用，不复制第二份。
import './styles/lids_tokens.css';
import './styles/shell.css';
import './styles/typography-controls.css';
import { trackInputMethod } from './shared/inputMethod';
import { App } from './app/App';
import { TOPICS_PATH } from './app/pages';

const releaseInputMethod = trackInputMethod(document);
if (import.meta.hot) import.meta.hot.dispose(releaseInputMethod);

const container = document.getElementById('root');
if (!container) throw new Error('页面缺少挂载点 #root');

createRoot(container).render(
  <StrictMode>
    <App />
  </StrictMode>,
);

// The approved system fallback renders immediately. Keep the full web font
// outside the initial navigation, then let CSS swap it in when it is ready.
function scheduleTypography() {
  const load = () => { void import('./styles/typography.css').catch(() => {}); };
  // Idle callbacks can run while the map and its thumbnails are still in
  // flight. Give them the existing two-second window before the 22 MB face.
  if (location.pathname === TOPICS_PATH) {
    window.setTimeout(load, 2000);
  } else if (typeof window.requestIdleCallback === 'function') {
    window.requestIdleCallback(load, { timeout: 2000 });
  } else {
    window.setTimeout(load, 0);
  }
}

if (document.readyState === 'complete') scheduleTypography();
else window.addEventListener('load', scheduleTypography, { once: true });
