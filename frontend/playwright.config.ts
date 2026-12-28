import { definePlaywrightConfig } from "./playwright.factory.ts";

export default definePlaywrightConfig({
  timeout: 120_000,
  use: { baseURL: "http://localhost:5173", snapshotDir: "tests/baselines" },
  webServer: [
    "proxy",
    "shared",
  ],
  projects: [
    {
      name: "smoke",
      grep: /@smoke/,
    },
    {
      name: "domain",
      grep: /@domain/,
    },
    {
      name: "persistence",
      grep: /@persistence/,
    },
    {
      name: "accessibility",
      grep: /@accessibility/,
    },
    {
      name: "full",
      grep: /@full/,
    },
  ],
});
