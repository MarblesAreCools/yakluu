import { defineConfig, devices } from "@playwright/test";

// Run `npm run build` first: these test the built desktop and phone apps.
/** A running `npm run dev`, to try something without building: only the desktop tests. */
const dev = process.env.YAKLUU_DEV_URL;

export default defineConfig({
  testDir: "tests",
  outputDir: "test-results/artifacts",
  fullyParallel: true,
  reporter: [["list"]],
  use: { trace: "off" },
  projects: [
    {
      name: "desktop",
      testMatch: ["ui.spec.ts", "games*.spec.ts"],
      use: {
        baseURL: dev ?? "http://localhost:4173",
        viewport: { width: 1080, height: 720 },
        // A fake microphone (it beeps) for Settings → Voice.
        permissions: ["microphone"],
        launchOptions: { args: ["--use-fake-ui-for-media-stream", "--use-fake-device-for-media-stream"] },
      },
    },
    {
      // iPhone screen and touch, in Chromium (the browser installed here and in CI).
      name: "phone",
      testMatch: "phone.spec.ts",
      use: { ...devices["iPhone 15"], browserName: "chromium", baseURL: "http://localhost:4174" },
    },
  ],
  webServer: dev ? [] : [
    { command: "npm run preview", url: "http://localhost:4173", reuseExistingServer: false, timeout: 60_000 },
    { command: "npm run preview:web", url: "http://localhost:4174", reuseExistingServer: false, timeout: 60_000 },
  ],
});
