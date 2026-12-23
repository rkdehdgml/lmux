import "./fontFaces";
import "@fontsource-variable/noto-sans-kr";
import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { installTitleDrag } from "./titleDrag";
import { blockWebviewDefaults } from "./webviewDefaults";
import "./styles.css";
import "./shell.css";

blockWebviewDefaults();
installTitleDrag();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
