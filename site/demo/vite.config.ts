import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// The app's own interface, built for the website with sample data in place of the Rust side.
export default defineConfig({
  root: import.meta.dirname,
  base: "./",
  plugins: [react()],
  build: { outDir: "../dist/demo", emptyOutDir: true, target: "safari15" },
});
