import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**", "**/.sysroot/**", "**/dist-packages/**"],
    },
  },
  build: {
    target: ["es2021", "chrome105", "safari15"],
    minify: "esbuild",
    cssMinify: true,
    reportCompressedSize: true,
    sourcemap: false,
    rollupOptions: {
      output: {
        manualChunks: {
          react: ["react", "react-dom"],
          xterm: ["@xterm/xterm", "@xterm/addon-fit", "@xterm/addon-web-links"],
          icons: ["lucide-react"],
        },
      },
    },
  },
});
