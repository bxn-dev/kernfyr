import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import test from 'node:test';
import i18n from 'i18next';
import en from '../resources/js/locales/en.json' with { type: 'json' };
import { translateMessage } from '../resources/js/messages.ts';

const t = await i18n.init({ lng: 'en', resources: { en: { translation: en } }, interpolation: { escapeValue: false } });

const locales = new URL('../resources/js/locales/', import.meta.url);
const placeholders = (text) => (text.match(/{{\w+}}|<\/?\w+>/g) ?? []).sort();

for (const file of readdirSync(locales).filter((name) => name.endsWith('.json'))) {
    test(`${file} has all UI strings, plural forms and placeholders`, () => {
        const code = file.slice(0, -5);
        assert.deepEqual(Intl.getCanonicalLocales(code), [code]);
        const forms = new Intl.PluralRules(code).resolvedOptions().pluralCategories;
        const translation = JSON.parse(readFileSync(new URL(file, locales), 'utf8'));
        assert.ok(translation.nativeName?.trim());
        for (const [section, entries] of Object.entries(en)) {
            if (section === 'nativeName') continue;
            for (const [key, template] of Object.entries(entries)) {
                if (key.endsWith('_one')) continue;
                const keys = key.endsWith('_other') ? forms.map((form) => key.replace(/other$/, form)) : [key];
                for (const name of keys) {
                    const text = translation[section]?.[name];
                    assert.ok(text?.trim(), `Missing ${section}.${name}`);
                    assert.deepEqual(placeholders(text), placeholders(template), `${section}.${name}`);
                }
            }
        }
    });
}

test('a Docker summary is not a project-prefixed message', () => {
    assert.equal(
        translateMessage(t, 'Projekte: 2 · Dienste: 6 · Hinweise: 1.'),
        'Projects: 2 · Services: 6 · Notes: 1.',
    );
});

test('a Docker failure does not hide the preceding APT and cleanup results', () => {
    assert.equal(
        translateMessage(t, 'APT · 1 ausstehend. Docker nicht erreichbar. Auf dem Gast als root „docker ps“ prüfen.'),
        'APT · 1 pending. Docker is unreachable. Run “docker ps” as root on the guest.',
    );
    assert.equal(
        translateMessage(
            t,
            '1 Paket installiert und geprüft. Autoremove: 2 entfernt. Autoclean: Cache bereinigt. app-1: Projekt seit der Prüfung verändert. Docker erneut prüfen.',
        ),
        'Installed and verified 1 package. Autoremove: 2 removed. Autoclean: Cache cleared. app-1: The project has changed since the last check. Check Docker again.',
    );
});

test('preserves identifiers and unknown diagnostics from agents', () => {
    assert.equal(translateMessage(t, 'app/web · 2 Container gestartet.'), 'app/web · 2 containers started.');
    assert.equal(translateMessage(t, 'APT · 0 ausstehend. api: E42: v1.2'), 'APT · 0 pending. api: E42: v1.2');
});
