import { isTauri } from "@tauri-apps/api/core";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { LanguageContext, pickLanguage, useText } from "./i18n";
import "./style.css";

/** The development address also opens in a browser, where nothing can reach the Rust side. */
function BrowserNotice() {
  const { t } = useText();
  return <p className="blank">{t("notInApp")}</p>;
}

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
