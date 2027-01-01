import { defineConfig } from "vitest/config";

const shared = new URL("./shared/ui/", import.meta.url).pathname.replace(/^\/(?=\w:)/, "");

export default defineConfig({
  // In a package the shared files lie beside the module's own.
  resolve: {
    alias: [
      {
        find: /^\.\/(compared|days|differences|format|page|parts|photo|photos|reminders|saver|text)\.js$/,
        replacement: `${shared}$1.js`,
      },
    ],
  },
  test: { environment: "jsdom", include: ["tests/*.test.js"] },
});
