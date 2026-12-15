import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { Api, takeToken } from './api';
import { App } from './App';
import './studio.css';

const root = createRoot(document.getElementById('root')!);
const token = takeToken(window.location, window.sessionStorage, window.history);
if (token) {
  root.render(
    <StrictMode>
      <App api={new Api(token)} />
    </StrictMode>,
  );
} else {
  root.render(
    <div className="empty">
      This page needs the address superdevkit-studio printed when it started (with <code>?token=</code>).
    </div>,
  );
}
