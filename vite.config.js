import { defineConfig } from "vite";
export default defineConfig({
  build: {
    rolldownOptions: {
      checks: {
        // This is a client-only SPA; dependency directives are not meaningful here.
        moduleLevelDirective: false,
      },
    },
  },
  server: {
    host: "0.0.0.0",
    fs: { deny: ["**/.superworkflow/**", "**/.env*", "**/.git/**"] },
    proxy: { "/api": { target: "http://127.0.0.1:4317", changeOrigin: true } },
  },
});
