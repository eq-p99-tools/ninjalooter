import { createRoot } from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauri } from "@tauri-apps/api/core";
import { App } from "./App";
import { Detail, detailTarget } from "./Detail";
import "./styles/raid.css";
const target = isTauri() && detailTarget(getCurrentWindow().label);
createRoot(document.getElementById("root")!).render(
  target ? <Detail {...target} /> : <App />,
);
