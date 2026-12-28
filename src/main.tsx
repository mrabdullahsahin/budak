import { isTauri } from "@tauri-apps/api/core";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { LanguageContext, pickLanguage, useText } from "./i18n";
import "./style.css";

/** The development address also opens in a browser, where nothing can reach the Rust side. */
function BrowserNotice() {
  const { t } = useText();
  return <p className="browser-notice">{t("notInApp")}</p>;
}

// macOS draws its window buttons over the sidebar, so the layout leaves room for them.
if (isTauri() && navigator.userAgent.includes("Mac OS")) document.documentElement.classList.add("mac");

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    {isTauri() ? (
      <App />
    ) : (
      <LanguageContext value={pickLanguage(null)}>
        <BrowserNotice />
      </LanguageContext>
    )}
  </StrictMode>,
);
