import { defineConfig } from 'vite'

// https://vite.dev/config/
export default defineConfig({
  // Keep every image its own file: small ones would end up inside the script.
  build: { assetsInlineLimit: 0 },
  devtools: {
    // Remove this `apply` property to enable devtools for build as well
    apply: 'serve',
  },
  server: {
    // `npm run dev` serves the page on :5173; these go to DoreenOS on the PC.
    proxy: {
      '/ws': { target: 'ws://localhost:7322', ws: true },
      '/view': 'http://localhost:7322',
      '/health': 'http://localhost:7322',
    },
  },
})
