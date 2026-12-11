import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { StartupUpdaterWindow } from "./components/UpdaterSplash";
import "./styles/theme.css";
import { installZhCN } from "./i18n/zh-CN";

installZhCN();

const params = new URLSearchParams(window.location.search);
const isUpdaterWindow = params.get("window") === "updater";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {isUpdaterWindow ? <StartupUpdaterWindow /> : <App />}
  </React.StrictMode>
);
