import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";
import { licences } from "./scripts/licences.mjs";

const LICENCES = "virtual:licences";

export default defineConfig({
  plugins: [
    react(),
    tailwindcss(),
    {
      name: "licences",
      resolveId: (id) => (id === LICENCES ? `\0${LICENCES}` : undefined),
      load: (id) =>
        id === `\0${LICENCES}` ? `export default ${JSON.stringify(licences())};` : undefined,
    },
  ],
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
