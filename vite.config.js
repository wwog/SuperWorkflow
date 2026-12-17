import { defineConfig } from "vite";
export default defineConfig({
  server: {
    host: "0.0.0.0",
    fs: { deny: ["**/.superworkflow/**", "**/.env*", "**/.git/**"] },
    proxy: { "/api": { target: "http://127.0.0.1:4317", changeOrigin: true } },
  },
});
