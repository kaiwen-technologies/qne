import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./app";
import i18n from "./i18n";
import { loadPreferences } from "./preferences";
import { profileStatus } from "./profile/api";
import "./styles.css";

const root = document.getElementById("root");
if (!root) throw new Error("missing #root");

// Loaded first, so the wrong theme or language is never shown.
const [preferences, profile] = await Promise.all([loadPreferences(), profileStatus()]);
if (preferences.language) await i18n.changeLanguage(preferences.language);
createRoot(root).render(
  <StrictMode>
    <App initial={preferences} profile={profile} />
  </StrictMode>,
);
