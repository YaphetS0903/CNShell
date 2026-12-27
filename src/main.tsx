import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@xterm/xterm/css/xterm.css";
import "uplot/dist/uPlot.min.css";
import "./styles.css";
import "./advanced.css";
import "./roadmap.css";
import "./platform.css";
import "./mcp.css";
import "./features/settings/settings.css";
import "./panel-font-size.css";
import "./accessibility.css";
import App from "./App";
import "./workspace.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode><App /></StrictMode>
);
