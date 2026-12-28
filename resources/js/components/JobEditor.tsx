import { useForm } from '@inertiajs/react';
import { useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { configHeaders, name, projects, sorted, weekdays } from '@/fleet';
import type { Fleet, Group, Scope, Spec, Target } from '@/types/fleet';
import { Actions, Dialog, ErrorMessage, Search } from './Controls';
import { Icon } from './Icon';

export const zone = Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
export function groups(fleet: Fleet, language: string) {
    return Object.entries(fleet.automation.groups).sort(([, a], [, b]) => a.name.localeCompare(b.name, language));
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
    const { t } = useTranslation();
    const [confirm, setConfirm] = useState(false);
    const form = useForm({ id, action: `delete_${type}` });
    const conflict = edit.stale && t('editor.stale');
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
                        {t('editor.delete')}
                    </button>
                )}
                <div className="ml-auto">
                    <Actions cancel={close} label={t('common.save')} disabled={busy || edit.stale} />
                </div>
            </div>
            {confirm && (
                <Dialog
                    title={type === 'rule' ? t('editor.deleteJob') : t('editor.deleteGroup')}
                    close={() => setConfirm(false)}
                >
                    <p>{title}</p>
                    <ErrorMessage>{conflict || form.errors.action}</ErrorMessage>
                    <div className="actions">
                        <button type="button" onClick={() => setConfirm(false)}>
                            {t('common.cancel')}
                        </button>
                        <button
                            type="button"
                            className="danger"
                            disabled={form.processing || edit.stale}
                            onClick={() => form.post('/automatisierung', edit.options)}
                        >
                            {t('editor.delete')}
                        </button>
                    </div>
                </Dialog>
            )}
        </>
    );
}

export function GroupEditor({ fleet, id, close }: Props) {
    const { t } = useTranslation();
    const edit = useEdit(fleet, close);
    const group = id ? fleet.automation.groups[id] : undefined;
    const form = useForm<{ action: string; id?: string; group: Group }>({
        action: 'group',
        id,
        group: group ?? { name: '', targets: [] },
    });
    const { targets } = form.data.group;
    return (
        <Dialog title={id ? t('jobs.editGroup') : t('jobs.createGroup')} close={close}>
            <form
                onSubmit={(event) => {
                    event.preventDefault();
                    form.transform((data) => ({ ...data, group: { ...data.group, name: data.group.name.trim() } }));
                    if (!edit.stale) form.post('/automatisierung', edit.options);
                }}
            >
                <label>
                    {t('editor.groupName')}
                    <input
                        maxLength={64}
                        required
                        value={form.data.group.name}
                        placeholder={t('editor.groupExample')}
                        onChange={(e) => form.setData('group.name', e.target.value)}
                    />
                </label>
                <fieldset>
                    <legend>
                        {t('editor.targets')} · {targets.length}
                    </legend>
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
                        {!fleet.targets.length && <p>{t('editor.noSystems')}</p>}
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
    const { t } = useTranslation();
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
                label={docker ? t('editor.searchStack') : t('editor.searchPackage')}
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
                        {docker && !value.includes('/') && <small>{t('editor.entireStack')}</small>}
                    </label>
                ))}
                {results.length > limit && (
                    <button type="button" className="plain" onClick={() => setLimit(limit + 100)}>
                        {t('editor.more')}
                    </button>
                )}
                {!results.length && <p>{options.size ? t('common.noMatches') : t('editor.noData')}</p>}
            </div>
            <small>
                {names.length
                    ? t('editor.selection', { names: names.join(', ') })
                    : t('editor.none', { count: options.size })}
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
    const { t } = useTranslation();
    return (
        <div>
            <label>
                {docker ? t('nav.Docker') : t('editor.packages')}
                <select
                    value={value.kind}
                    onChange={(e) => change({ ...value, kind: e.target.value as Selection['kind'] })}
                >
                    <option value="off">{t('editor.exclude')}</option>
                    <option value="all">{docker ? t('editor.allServices') : t('editor.allPackages')}</option>
                    <option value="only">{t('editor.only')}</option>
                    <option value="except">{t('editor.except')}</option>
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
    const { t, i18n } = useTranslation();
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
        if (!packages && !docker) return form.setError('action', t('editor.chooseScope'));
        if (packages && packages.kind !== 'all' && !packages.names.length)
            return form.setError('action', t('editor.choosePackage'));
        if (docker && docker.kind !== 'all' && !docker.names.length)
            return form.setError('action', t('editor.chooseStack'));
        if (data.rhythm === 'weekly' && !data.days.length) return form.setError('action', t('editor.chooseDay'));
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
        <Dialog title={id ? t('jobs.edit') : t('jobs.create')} close={close}>
            <form
                onSubmit={(event) => {
                    event.preventDefault();
                    submit();
                }}
            >
                <label>
                    {t('editor.name')}
                    <input
                        required
                        maxLength={64}
                        value={data.name}
                        onChange={(e) => setData('name', e.target.value)}
                        placeholder={t('editor.example')}
                    />
                </label>
                <div className="pair">
                    <label>
                        {t('editor.group')}
                        <select value={data.group} onChange={(e) => setData('group', e.target.value)}>
                            <option value="">{t('jobs.all')}</option>
                            {groups(fleet, i18n.language).map(([key, g]) => (
                                <option key={key} value={key}>
                                    {g.name}
                                </option>
                            ))}
                            {data.group && !group && (
                                <option value={data.group} disabled>
                                    {t('runs.removed')}
                                </option>
                            )}
                        </select>
                    </label>
                    <label>
                        {t('editor.action')}
                        <select value={data.mode} onChange={(e) => setData('mode', e.target.value as Spec['mode'])}>
                            <option value="check">{t('jobs.check')}</option>
                            <option value="apply">{t('editor.apply')}</option>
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
                        {t('editor.pilot')}
                    </label>
                )}
                <ScopeField targets={targets} value={data.packages} change={(next) => setData('packages', next)} />
                {data.mode === 'apply' &&
                    ['only', 'except'].includes(data.packages.kind) &&
                    fleet.automation.apt.autoremove && <p>{t('editor.cleanup')}</p>}
                <ScopeField targets={targets} value={data.docker} change={(next) => setData('docker', next)} docker />
                <label>
                    {t('editor.schedule')}
                    <select value={data.rhythm} onChange={(e) => setData('rhythm', e.target.value)}>
                        <option value="manual">{t('jobs.manual')}</option>
                        <option value="daily">{t('jobs.daily')}</option>
                        <option value="weekly">{t('editor.weekly')}</option>
                    </select>
                </label>
                {data.rhythm === 'weekly' && (
                    <fieldset>
                        <legend>{t('editor.days')}</legend>
                        <div className="week">
                            {weekdays().map((day, i) => (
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
                        <legend>{t('editor.window')}</legend>
                        <div className="window">
                            <label>
                                {t('editor.start')}
                                <input
                                    type="time"
                                    required
                                    value={data.time}
                                    onChange={(e) => setData('time', e.target.value)}
                                />
                            </label>
                            <label>
                                {t('editor.duration')}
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
                                {t('editor.zone')}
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
