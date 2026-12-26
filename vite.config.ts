import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import path from "path";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      "@": path.resolve(__dirname, "./src"),
    },
  },
  clearScreen: false,
  build: {
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (id.includes("node_modules/react-dom") || id.includes("node_modules/react/")) {
            return "vendor-react";
          }
          if (id.includes("node_modules/@ui-sdk")) {
            return "vendor-liquid-glass";
          }
          if (id.includes("node_modules/@tauri-apps")) {
            return "vendor-tauri";
          }
          if (id.includes("node_modules/")) {
            return "vendor";
          }
          if (id.includes("/src/SettingsScreen") || id.includes("\\src\\SettingsScreen")) {
            return "screen-settings";
          }
          if (id.includes("/src/NowPlayingSheet") || id.includes("\\src\\NowPlayingSheet")) {
            return "screen-now-playing";
          }
          if (id.includes("/src/LibraryScreen") || id.includes("\\src\\LibraryScreen")) {
            return "screen-library";
          }
          if (id.includes("/src/SearchScreen") || id.includes("\\src\\SearchScreen")) {
            return "screen-search";
          }
        },
      },
    },
  },
  server: {
    strictPort: true,
    port: 1420,
    watch: {
      ignored: ["**/src-tauri/**", "**/target/**", "**/crates/**"],
    },
  },
});
