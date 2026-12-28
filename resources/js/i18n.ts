import i18n from 'i18next';
import { initReactI18next } from 'react-i18next';
import type english from './locales/en.json';

declare module 'i18next' {
    interface CustomTypeOptions {
        resources: { translation: typeof english };
    }
}

// Copy en.json to <language tag>.json and translate the values, including nativeName.
const files = import.meta.glob<typeof english>('./locales/*.json', { eager: true, import: 'default' });
const resources = Object.fromEntries(
    Object.entries(files).map(([path, translation]) => [
        path.slice('./locales/'.length, -'.json'.length),
        { translation },
    ]),
);
export const languages = Object.entries(resources).map(([code, { translation }]) => ({
    code,
    name: translation.nativeName,
}));

const storageKey = 'kernfyr.language';

function preferredLanguage() {
    try {
        const saved = localStorage.getItem(storageKey);
        if (saved && Object.hasOwn(resources, saved)) return saved;
    } catch {
        // Storage can be disabled even when the browser allows cookies.
    }
    const language = document.documentElement.lang;
    return Object.hasOwn(resources, language) ? language : 'en';
}

i18n.on('languageChanged', (language) => {
    document.documentElement.lang = language;
    document.documentElement.dir = i18n.dir(language);
});

void i18n.use(initReactI18next).init({
    resources,
    lng: preferredLanguage(),
    fallbackLng: 'en',
    initAsync: false,
    interpolation: { escapeValue: false },
});

export function chooseLanguage(language: string) {
    void i18n.changeLanguage(language);
    try {
        localStorage.setItem(storageKey, language);
    } catch {
        // The current page still uses the selected language.
    }
}
