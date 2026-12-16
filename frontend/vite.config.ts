import { defineConfig } from "vite"
import react from "@vitejs/plugin-react"
import tauri from "../crates/nodedeck-desktop/tauri.conf.json"

const dev = new URL(tauri.build.devUrl)

export default defineConfig({
  plugins: [react()],
  server: { host: dev.hostname, port: Number(dev.port), strictPort: true },
})
