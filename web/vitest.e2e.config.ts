import { defineConfig } from "vitest/config";
import { fileURLToPath } from "node:url";

// The tests wait for the worker and for cache refreshes, which is several times slower on shared CI
// runners. The limit sits above their own 30 s waits, so a real hang reports what it was waiting for.
export default defineConfig({
  resolve: { alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) } },
  test: { environment: "node", include: ["e2e/**/*.e2e.test.ts"], testTimeout: 90_000 },
});
