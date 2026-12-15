import { defineConfig } from "vite";
// This is a client-only WebView. Strip React Server Component boundaries before Rollup.
export default defineConfig({
  plugins: [
    {
      name: "desktop-client",
      enforce: "pre",
      transform(code, id) {
        if (id.includes("node_modules") && /^["']use client["'];/.test(code))
          return code.replace(/^["']use client["'];/, "");
      },
    },
  ],
  build: {
    rollupOptions: { input: ["index.html", "note.html"] },
    chunkSizeWarningLimit: 2200,
  },
});
