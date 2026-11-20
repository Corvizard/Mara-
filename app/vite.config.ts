import { defineConfig } from "vite";

// Tauri expects a fixed port and readable Rust errors; ignore the Rust side when watching.
export default defineConfig({
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
});
