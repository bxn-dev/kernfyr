import { Head, Link, useForm } from '@inertiajs/react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ErrorMessage, productName } from '@/components/Controls';
import { configHeaders } from '@/fleet';
import { chooseLanguage, languages } from '@/i18n';
import type { Fleet } from '@/types/fleet';

const policies = ['allow_removals', 'autoremove', 'autoclean'] as const;

export default function Settings({ fleet: { automation, central, config_revision } }: { fleet: Fleet }) {
    const { t, i18n } = useTranslation();
    const [revision] = useState(config_revision);
    const stale = revision !== config_revision;
    const form = useForm({ action: 'settings', allow_major: automation.allow_major, apt: automation.apt });
    const { data } = form;
    return (
        <main id="content">
            <Head title={t('nav.Settings')} />
            <div className="page-title page-meta">
                <h1>{t('nav.Settings')}</h1>
                <span>
                    {productName} v{central.version} · {central.arch}
                </span>
            </div>
            <div className="policies grid">
                <label className="language">
                    <strong>{t('settings.language')}</strong>
                    <span id="language-help">{t('settings.languageHelp')}</span>
                    <select
                        aria-label={t('settings.language')}
                        aria-describedby="language-help"
                        value={i18n.language}
                        onChange={(event) => chooseLanguage(event.target.value)}
                    >
                        {languages.map(({ code, name }) => (
                            <option key={code} value={code} lang={code}>
                                {name}
                            </option>
                        ))}
                    </select>
                </label>
                <form
                    onSubmit={(event) => {
                        event.preventDefault();
                        if (!stale)
                            form.post('/automatisierung', {
                                headers: configHeaders(revision),
                                preserveScroll: true,
                                preserveState: 'errors',
                            });
                    }}
                >
                    <fieldset disabled={form.processing}>
                        <legend>{t('settings.system')}</legend>
                        {policies.map((key) => (
                            <label key={key}>
                                <strong>{t(`settings.${key}`)}</strong>
                                <span id={key}>{t(`settings.${key}Help`)}</span>
                                <input
                                    type="checkbox"
                                    role="switch"
                                    aria-describedby={key}
                                    aria-label={t(`settings.${key}`)}
                                    checked={data.apt[key]}
                                    onChange={(e) => form.setData('apt', { ...data.apt, [key]: e.target.checked })}
                                />
                            </label>
                        ))}
                        <p>{t('settings.cleanup')}</p>
                    </fieldset>
                    <fieldset disabled={form.processing}>
                        <legend>{t('settings.docker')}</legend>
                        <label>
                            <strong>{t('settings.major')}</strong>
                            <span id="major">{t('settings.majorHelp')}</span>
                            <input
                                type="checkbox"
                                role="switch"
                                aria-describedby="major"
                                aria-label={t('settings.major')}
                                checked={data.allow_major}
                                onChange={(e) => form.setData('allow_major', e.target.checked)}
                            />
                        </label>
                    </fieldset>
                    <ErrorMessage>{stale ? t('settings.stale') : form.errors.action}</ErrorMessage>
                    <div className="actions">
                        {stale ? (
                            <Link className="text-link" href="/einstellungen" preserveScroll>
                                {form.isDirty ? t('settings.discard') : t('settings.load')}
                            </Link>
                        ) : (
                            form.isDirty && (
                                <button
                                    type="button"
                                    disabled={form.processing}
                                    onClick={() => form.resetAndClearErrors()}
                                >
                                    {t('common.reset')}
                                </button>
                            )
                        )}
                        <button className="primary" type="submit" disabled={stale || !form.isDirty || form.processing}>
                            {t('common.save')}
                        </button>
                    </div>
                </form>
            </div>
        </main>
    );
}
