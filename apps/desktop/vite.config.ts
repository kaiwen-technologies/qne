import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  server: { host: "127.0.0.1", port: 1420, strictPort: true },
  // Every file stays a file: the security policy lets no font come from inside a style sheet.
  build: { target: "chrome120", assetsInlineLimit: 0 },
  test: {
    environment: "jsdom",
    setupFiles: "src/test-setup.ts",
    // Otherwise tests get an empty text for the style sheet.
    css: { include: /styles\.css/ },
  },
});
