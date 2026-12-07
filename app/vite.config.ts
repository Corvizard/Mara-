import { defineConfig } from "vite";

// Tauri expects a fixed port and readable Rust errors; ignore the Rust side when watching.
// `--mode sync` (npm run build:sync / dev:sync) builds Mara Sync: the flag is set here, not
// in a .env file, because .env files are git-ignored and CI would build without it.
export default defineConfig(({ mode }) => ({
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  define: mode === "sync" ? { "import.meta.env.VITE_MARA_SYNC": JSON.stringify("1") } : {},
}));
