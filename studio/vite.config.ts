import { defineConfig } from 'vitest/config';
import react from '@vitejs/plugin-react';

// `npm run dev` serves the app with Vite and sends /api to the studio's server, which runs beside it
// with `--port 7400 --no-open` (STUDIO_PORT names another port). The server refuses pages of other
// origins, so the proxy leaves the browser's Origin out; the token still guards the API.
const serverPort = process.env.STUDIO_PORT ?? '7400';

export default defineConfig({
  plugins: [react()],
  // one file of about 900 kB (React and CodeMirror), loaded from this machine: no reason to split it
  build: { chunkSizeWarningLimit: 1500 },
  server: {
    proxy: {
      '/api': {
        target: `http://127.0.0.1:${serverPort}`,
        changeOrigin: true,
        configure: (proxy) => proxy.on('proxyReq', (request) => request.removeHeader('origin')),
      },
    },
  },
  test: {
    include: ['src/**/*.test.ts'],
  },
});
