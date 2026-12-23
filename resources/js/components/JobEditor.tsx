import { useForm } from '@inertiajs/react';
import { useMemo, useState } from 'react';
import { configHeaders, name, projects, sorted } from '@/fleet';
import type { Fleet, Group, Scope, Spec, Target } from '@/types/fleet';
import { Actions, Dialog, ErrorMessage, Search } from './Controls';
import { Icon } from './Icon';

export const days = ['Mo', 'Di', 'Mi', 'Do', 'Fr', 'Sa', 'So'];
export const zone = Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
export function groups(fleet: Fleet) {
    return Object.entries(fleet.automation.groups).sort(([, a], [, b]) => a.name.localeCompare(b.name, 'de'));
}

function toggle<T>(values: T[], key: T) {
    return values.includes(key) ? values.filter((x) => x !== key) : [...values, key];
}

type Props = { fleet: Fleet; id?: string; close: () => void };

function useEdit(fleet: Fleet, close: () => void) {
    const [revision] = useState(fleet.config_revision);
    return {
        stale: revision !== fleet.config_revision,
        options: { headers: configHeaders(revision), preserveScroll: true, onSuccess: close },
    };
}

function Footer({
    id,
    type,
    title,
    busy,
    error,
    edit,
    close,
}: {
    id?: string;
    type: 'rule' | 'group';
    title?: string;
    busy: boolean;
    error?: string;
    edit: ReturnType<typeof useEdit>;
    close: () => void;
}) {
    const [confirm, setConfirm] = useState(false);
    const form = useForm({ id, action: `delete_${type}` });
    const conflict =
        edit.stale && 'Die Konfiguration hat sich geändert. Öffne den Editor erneut, um den neuen Stand zu prüfen.';
    return (
        <>
            <ErrorMessage>{conflict || error}</ErrorMessage>
            <div className="between">
                {id && (
                    <button
                        type="button"
                        disabled={busy || edit.stale}
                        className="plain err"
                        onClick={() => setConfirm(true)}
                    >
                        <Icon icon="trash" />
                        Löschen
                    </button>
                )}
                <div className="ml-auto">
                    <Actions cancel={close} label="Speichern" disabled={busy || edit.stale} />
                </div>
            </div>
            {confirm && (
                <Dialog title={type === 'rule' ? 'Job löschen?' : 'Gruppe löschen?'} close={() => setConfirm(false)}>
                    <p>{title}</p>
                    <ErrorMessage>{conflict || form.errors.action}</ErrorMessage>
                    <div className="actions">
                        <button type="button" onClick={() => setConfirm(false)}>
                            Abbrechen
                        </button>
                        <button
                            type="button"
                            className="danger"
                            disabled={form.processing || edit.stale}
                            onClick={() => form.post('/automatisierung', edit.options)}
                        >
                            Löschen
                        </button>
                    </div>
                </Dialog>
            )}
        </>
    );
}

export function GroupEditor({ fleet, id, close }: Props) {
    const edit = useEdit(fleet, close);
    const group = id ? fleet.automation.groups[id] : undefined;
    const form = useForm<{ action: string; id?: string; group: Group }>({
        action: 'group',
        id,
        group: group ?? { name: '', targets: [] },
    });
    const { targets } = form.data.group;
    return (
        <Dialog title={id ? 'Gruppe bearbeiten' : 'Gruppe erstellen'} close={close}>
            <form
                onSubmit={(event) => {
                    event.preventDefault();
                    form.transform((data) => ({ ...data, group: { ...data.group, name: data.group.name.trim() } }));
                    if (!edit.stale) form.post('/automatisierung', edit.options);
                }}
            >
                <label>
                    Gruppenname
                    <input
                        maxLength={64}
                        required
                        value={form.data.group.name}
                        placeholder="z. B. Webserver"
                        onChange={(e) => form.setData('group.name', e.target.value)}
                    />
                </label>
                <fieldset>
                    <legend>Zielsysteme · {targets.length}</legend>
                    <div className="choices">
                        {sorted(fleet.targets).map((t) => (
                            <label key={t.id}>
                                <input
                                    type="checkbox"
                                    checked={targets.includes(t.id)}
                                    onChange={() => form.setData('group.targets', toggle(targets, t.id))}
                                />
                                {name(t)}
                                <code>{t.host}</code>
                            </label>
                        ))}
                        {!fleet.targets.length && <p>Noch keine Systeme verbunden.</p>}
                    </div>
                </fieldset>
                <Footer
                    type="group"
                    edit={edit}
                    id={id}
                    title={group?.name}
                    busy={form.processing}
                    error={form.errors.action}
                    close={close}
                />
            </form>
        </Dialog>
    );
}

type Selection = { kind: Scope['kind'] | 'off'; names: string[] };

function initial(scope: Scope | null): Selection {
    return { kind: scope?.kind ?? 'off', names: scope && scope.kind !== 'all' ? scope.names : [] };
}

function scope({ kind, names }: Selection): Scope | null {
    if (kind === 'off') return null;
    return kind === 'all' ? { kind } : { kind, names };
}

function inventory(targets: Target[], docker: boolean) {
    const keys = new Set<string>();
    for (const target of targets) {
        if (docker) {
            for (const stack of projects(target)) {
                keys.add(stack.name);
                for (const service of stack.services) keys.add(`${stack.name}/${service.name}`);
            }
        } else {
            for (const pkg of target.report.inventory?.packages ?? []) keys.add(pkg);
        }
    }
    return [...keys].sort();
}

function Picker({
    targets,
    docker,
    names,
    select,
}: {
    targets: Target[];
    docker: boolean;
    names: string[];
    select: (next: string[]) => void;
}) {
    const [search, setSearch] = useState('');
    const [limit, setLimit] = useState(100);
    const items = useMemo(() => inventory(targets, docker), [targets, docker]);
    // Keep an existing selection editable even if the group or inventory changed.
    const options = new Set([...items, ...names]);
    const term = search.trim().toLowerCase();
    const results = [...options].filter((value) => value.toLowerCase().includes(term));
    return (
        <div className="picker">
            <Search
                label={docker ? 'Stack oder Stack/Dienst suchen' : 'Installiertes Paket suchen'}
                value={search}
                onChange={(value) => {
                    setSearch(value);
                    setLimit(100);
                }}
            />
            <div className="choices">
                {results.slice(0, limit).map((value) => (
                    <label key={value}>
                        <input
                            type="checkbox"
                            checked={names.includes(value)}
                            onChange={() => select(toggle(names, value))}
                        />
                        <code>{value}</code>
                        {docker && !value.includes('/') && <small>Ganzer Stack</small>}
                    </label>
                ))}
                {results.length > limit && (
                    <button type="button" className="plain" onClick={() => setLimit(limit + 100)}>
                        Mehr anzeigen
                    </button>
                )}
                {!results.length && <p>{options.size ? 'Keine Treffer.' : 'Noch kein Bestand in dieser Gruppe.'}</p>}
            </div>
            <small>
                {names.length ? `Auswahl: ${names.join(', ')}` : `${options.size} Einträge · nichts ausgewählt`}
            </small>
        </div>
    );
}

function ScopeField({
    targets,
    docker = false,
    value,
    change,
}: {
    targets: Target[];
    docker?: boolean;
    value: Selection;
    change: (next: Selection) => void;
}) {
    return (
        <div>
            <label>
                {docker ? 'Docker' : 'APT-Pakete'}
                <select
                    value={value.kind}
                    onChange={(e) => change({ ...value, kind: e.target.value as Selection['kind'] })}
                >
                    <option value="off">Nicht einbeziehen</option>
                    <option value="all">
                        {docker ? 'Alle laufenden Dienste' : 'Alle Pakete · vollständiges Systemupdate'}
                    </option>
                    <option value="only">Nur Auswahl</option>
                    <option value="except">Alle außer Auswahl</option>
                </select>
            </label>
            {(value.kind === 'only' || value.kind === 'except') && (
                <Picker
                    targets={targets}
                    docker={docker}
                    names={value.names}
                    select={(names) => change({ ...value, names })}
                />
            )}
        </div>
    );
}

export function JobEditor({ fleet, id, close }: Props) {
    const edit = useEdit(fleet, close);
    const spec = id ? fleet.automation.rules[id]?.spec : undefined;
    const schedule = spec?.schedule;
    const form = useForm({
        action: 'rule',
        name: spec?.name ?? '',
        group: spec?.group ?? '',
        pilot: spec?.pilot ?? false,
        mode: spec?.mode ?? 'check',
        packages: initial(spec ? spec.packages : { kind: 'all' }),
        docker: initial(spec?.docker ?? null),
        rhythm: !schedule ? 'manual' : schedule.days.length === 7 ? 'daily' : 'weekly',
        days: schedule && schedule.days.length < 7 ? schedule.days : [1],
        time: schedule?.time ?? '03:00',
        minutes: String(schedule?.minutes ?? 60),
        zone: schedule?.zone ?? zone,
    });
    const { data, setData } = form;
    const group = fleet.automation.groups[data.group];
    const targets = useMemo(
        () => (group ? fleet.targets.filter((t) => group.targets.includes(t.id)) : fleet.targets),
        [group, fleet.targets],
    );
    function submit() {
        const packages = scope(data.packages);
        const docker = scope(data.docker);
        if (!packages && !docker) return form.setError('action', 'Wähle APT-Pakete oder Docker-Dienste aus.');
        if (packages && packages.kind !== 'all' && !packages.names.length)
            return form.setError('action', 'Wähle mindestens ein Paket.');
        if (docker && docker.kind !== 'all' && !docker.names.length)
            return form.setError('action', 'Wähle mindestens einen Stack oder Dienst.');
        if (data.rhythm === 'weekly' && !data.days.length)
            return form.setError('action', 'Wähle mindestens einen Wochentag.');
        const next: Spec = {
            name: data.name.trim(),
            group: data.group || null,
            pilot: !!data.group && data.pilot,
            mode: data.mode,
            packages,
            docker,
            schedule:
                data.rhythm === 'manual'
                    ? null
                    : {
                          days: data.rhythm === 'daily' ? [1, 2, 3, 4, 5, 6, 7] : [...data.days].sort((a, b) => a - b),
                          time: data.time,
                          minutes: Number(data.minutes),
                          zone: data.zone.trim(),
                      },
        };
        form.transform(() => ({ action: 'rule', id, spec: next }));
        if (!edit.stale) form.post('/automatisierung', edit.options);
    }
    return (
        <Dialog title={id ? 'Job bearbeiten' : 'Job erstellen'} close={close}>
            <form
                onSubmit={(event) => {
                    event.preventDefault();
                    submit();
                }}
            >
                <label>
                    Jobname
                    <input
                        required
                        maxLength={64}
                        value={data.name}
                        onChange={(e) => setData('name', e.target.value)}
                        placeholder="z. B. Systemupdate am Sonntag"
                    />
                </label>
                <div className="pair">
                    <label>
                        Gruppe
                        <select value={data.group} onChange={(e) => setData('group', e.target.value)}>
                            <option value="">Alle</option>
                            {groups(fleet).map(([key, g]) => (
                                <option key={key} value={key}>
                                    {g.name}
                                </option>
                            ))}
                            {data.group && !group && (
                                <option value={data.group} disabled>
                                    Entfernt
                                </option>
                            )}
                        </select>
                    </label>
                    <label>
                        Aktion
                        <select value={data.mode} onChange={(e) => setData('mode', e.target.value as Spec['mode'])}>
                            <option value="check">Nur prüfen</option>
                            <option value="apply">Prüfen und aktualisieren</option>
                        </select>
                    </label>
                </div>
                {group && (
                    <label className="toolbar">
                        <input
                            type="checkbox"
                            checked={data.pilot}
                            onChange={(e) => setData('pilot', e.target.checked)}
                        />
                        Erst auf einem erreichbaren System testen
                    </label>
                )}
                <ScopeField targets={targets} value={data.packages} change={(next) => setData('packages', next)} />
                {data.mode === 'apply' &&
                    ['only', 'except'].includes(data.packages.kind) &&
                    fleet.automation.apt.autoremove && (
                        <p>Nach dem Update entfernt APT verwaiste Abhängigkeiten auch außerhalb der Auswahl.</p>
                    )}
                <ScopeField targets={targets} value={data.docker} change={(next) => setData('docker', next)} docker />
                <label>
                    Ausführung
                    <select value={data.rhythm} onChange={(e) => setData('rhythm', e.target.value)}>
                        <option value="manual">Manuell</option>
                        <option value="daily">Täglich</option>
                        <option value="weekly">Wöchentlich</option>
                    </select>
                </label>
                {data.rhythm === 'weekly' && (
                    <fieldset>
                        <legend>Wochentage</legend>
                        <div className="week">
                            {days.map((day, i) => (
                                <label key={day}>
                                    <input
                                        type="checkbox"
                                        checked={data.days.includes(i + 1)}
                                        onChange={() => setData('days', toggle(data.days, i + 1))}
                                    />
                                    {day}
                                </label>
                            ))}
                        </div>
                    </fieldset>
                )}
                {data.rhythm !== 'manual' && (
                    <fieldset>
                        <legend>Wartungsfenster</legend>
                        <div className="window">
                            <label>
                                Beginn
                                <input
                                    type="time"
                                    required
                                    value={data.time}
                                    onChange={(e) => setData('time', e.target.value)}
                                />
                            </label>
                            <label>
                                Dauer (Min.)
                                <input
                                    type="number"
                                    required
                                    min={1}
                                    max={720}
                                    value={data.minutes}
                                    onChange={(e) => setData('minutes', e.target.value)}
                                />
                            </label>
                            <label>
                                Zeitzone
                                <input
                                    required
                                    spellCheck={false}
                                    value={data.zone}
                                    placeholder="Europe/Berlin"
                                    onChange={(e) => setData('zone', e.target.value)}
                                />
                            </label>
                        </div>
                    </fieldset>
                )}
                <Footer
                    type="rule"
                    edit={edit}
                    title={spec?.name}
                    id={id}
                    busy={form.processing}
                    error={form.errors.action}
                    close={close}
                />
            </form>
        </Dialog>
    );
}
