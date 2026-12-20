import React, { createContext, useContext } from "react";
import { TRANSLATIONS, type AppLanguage, type TranslationKey } from "./translations";

interface I18nContextValue {
  lang: AppLanguage;
  t: (key: TranslationKey) => string;
}

const I18nContext = createContext<I18nContextValue>({
  lang: "en",
  t: (key) => TRANSLATIONS.en[key],
});

export const I18nProvider: React.FC<{
  lang: AppLanguage;
  children: React.ReactNode;
}> = ({ lang, children }) => {
  const dict = TRANSLATIONS[lang] ?? TRANSLATIONS.en;
  const value: I18nContextValue = {
    lang,
    t: (key) => dict[key] ?? TRANSLATIONS.en[key],
  };
  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
};

export function useI18n(): I18nContextValue {
  return useContext(I18nContext);
}
