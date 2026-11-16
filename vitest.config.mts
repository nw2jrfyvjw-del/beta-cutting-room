import { defineConfig } from "vitest/config";

// BETA Cutting Room tests only. Tests that need a built WASM module skip until
// `npm run build:static -w @beta/marker-web` has built all six WASM files.
export default defineConfig({
  test: {
    // Keep the public gate usable on small computers and shared build hosts.
    maxWorkers: 3,
    include: [
      "marker/packages/*/test/**/*.test.ts",
      "marker/apps/*/src/**/*.test.{ts,tsx}",
    ],
  },
});
