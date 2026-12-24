import i18next from "i18next";
import { initReactI18next } from "react-i18next";
import en from "./en.json";
import tr from "./tr.json";

/** Each language is listed by its own name, whatever the current language is. */
export const LANGUAGES = { en: "English", tr: "Türkçe" } as const;
export type Language = keyof typeof LANGUAGES;

i18next.on("languageChanged", (language) => {
  document.documentElement.lang = language;
});

i18next.use(initReactI18next).init({
  resources: { en: { translation: en }, tr: { translation: tr } },
  lng: navigator.language.toLowerCase().startsWith("tr") ? "tr" : "en",
  fallbackLng: "en",
  interpolation: { escapeValue: false }, // React escapes values.
});

export default i18next;
