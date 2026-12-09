import path from 'node:path'
import tailwindcss from '@tailwindcss/vite'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

// base "./" keeps every asset path relative, so the build works at any address
// (GitHub Pages serves it under /scaler/, a custom domain at /).
export default defineConfig({
  base: './',
  plugins: [react(), tailwindcss()],
  resolve: { alias: { src: path.resolve(import.meta.dirname, './src') } },
  server: { port: 5180 },
  build: { target: 'es2022', outDir: 'dist', emptyOutDir: true },
})
