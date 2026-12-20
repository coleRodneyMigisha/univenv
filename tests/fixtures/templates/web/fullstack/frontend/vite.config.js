// Vite settings. The React plugin adds fast refresh while you edit.
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
});
