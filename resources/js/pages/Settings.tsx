import { Head, Link, useForm } from '@inertiajs/react';
import { useState } from 'react';
import { ErrorMessage, productName } from '@/components/Controls';
import { configHeaders } from '@/fleet';
import type { Fleet } from '@/types/fleet';

const policies = [
    [
        'allow_removals',
        'Nötige Paketentfernungen erlauben',
        'Proxmox VE und Raspberry Pi OS nutzen full-upgrade. Ohne Erlaubnis stoppt das Update, wenn APT Pakete entfernen müsste.',
    ],
    ['autoremove', 'Verwaiste Abhängigkeiten entfernen', 'Nach dem Update führt der Agent apt autoremove aus.'],
    [
        'autoclean',
        'Veraltete Downloads löschen',
        'apt autoclean entfernt nicht mehr verfügbare Pakete aus dem Download-Cache.',
    ],
] as const;

export default function Settings({ fleet: { automation, central, config_revision } }: { fleet: Fleet }) {
    const [revision] = useState(config_revision);
    const stale = revision !== config_revision;
    const form = useForm({ action: 'settings', allow_major: automation.allow_major, apt: automation.apt });
    const { data } = form;
    return (
        <main id="content">
            <Head title="Einstellungen" />
            <div className="page-title page-meta">
                <h1>Einstellungen</h1>
                <span>
                    {productName} v{central.version} · {central.arch}
                </span>
            </div>
            <form
                className="policies"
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
                    <legend>APT · Systemupdates</legend>
                    {policies.map(([key, title, description]) => (
                        <label key={key}>
                            <strong>{title}</strong>
                            <span id={key}>{description}</span>
                            <input
                                type="checkbox"
                                role="switch"
                                aria-describedby={key}
                                aria-label={title}
                                checked={data.apt[key]}
                                onChange={(e) => form.setData('apt', { ...data.apt, [key]: e.target.checked })}
                            />
                        </label>
                    ))}
                    <p>
                        Die Bereinigung gilt für das ganze System, auch nach Fehlern und bei einer Paketauswahl. Reine
                        Prüfungen lösen sie nicht aus.
                    </p>
                </fieldset>
                <fieldset disabled={form.processing}>
                    <legend>Docker · Wartungsjobs</legend>
                    <label>
                        <strong>Major-Updates automatisch installieren</strong>
                        <span id="major">Sonst gibst du neue Hauptversionen einzeln frei.</span>
                        <input
                            type="checkbox"
                            role="switch"
                            aria-describedby="major"
                            aria-label="Major-Updates automatisch installieren"
                            checked={data.allow_major}
                            onChange={(e) => form.setData('allow_major', e.target.checked)}
                        />
                    </label>
                </fieldset>
                <ErrorMessage>
                    {stale
                        ? 'Die Konfiguration hat sich geändert. Lade den aktuellen Stand, bevor du weiterarbeitest.'
                        : form.errors.action}
                </ErrorMessage>
                <div className="actions">
                    {stale ? (
                        <Link className="text-link" href="/einstellungen" preserveScroll>
                            {form.isDirty ? 'Entwurf verwerfen und neu laden' : 'Aktuellen Stand laden'}
                        </Link>
                    ) : (
                        form.isDirty && (
                            <button type="button" disabled={form.processing} onClick={() => form.resetAndClearErrors()}>
                                Zurücksetzen
                            </button>
                        )
                    )}
                    <button className="primary" type="submit" disabled={stale || !form.isDirty || form.processing}>
                        Speichern
                    </button>
                </div>
            </form>
        </main>
    );
}
