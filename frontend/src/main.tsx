import { StrictMode } from "react"
import { createRoot } from "react-dom/client"
import { applyUiConfigCssVars } from "./config/uiConfig"
import "./shell.css"
import App from "./App"

applyUiConfigCssVars()
createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
)
