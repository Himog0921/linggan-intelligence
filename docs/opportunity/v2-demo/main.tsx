import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
// 与 apps/web/src/main.tsx 相同的全局样式来源：直接引用仓库文件，不复制第二份。
import '@web/styles/lids_tokens.css';
import '@web/styles/shell.css';
import '@web/styles/typography-controls.css';
import './typography.css';
import { trackInputMethod } from '@web/shared/inputMethod';
import { OpportunityV2 } from './OpportunityV2';

trackInputMethod(document);
// 演示页没有路由：除页内锚点外，所有站内链接只停留在本页。
document.addEventListener('click', event => {
  const link = (event.target as Element).closest?.('a');
  if (link && !(link.getAttribute('href') ?? '').startsWith('#')) event.preventDefault();
});
createRoot(document.getElementById('root')!).render(<StrictMode><OpportunityV2 /></StrictMode>);
