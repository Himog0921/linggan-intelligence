import React from 'react';
import { createRoot } from 'react-dom/client';
import '../extensionPublicPath.js';
import App from './App.jsx';

const root = document.getElementById('root');
if (root) {
  createRoot(root).render(<App />);
}
