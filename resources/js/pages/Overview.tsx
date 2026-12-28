import { Head, Link } from '@inertiajs/react';
import type { TFunction } from 'i18next';
import { memo, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Apt, Services } from '@/components/Apt';
import { AppliancePanel } from '@/components/Appliance';
import { Compose } from '@/components/Compose';
import { Empty, revealSelection, Search, SkipLink } from '@/components/Controls';
import { Enrollment } from '@/components/Enrollment';
import { Icon, type SymbolName } from '@/components/Icon';
import { Agent, TargetNotes, Transmission } from '@/components/Operations';
import { ActivityChart, Runs } from '@/components/Runs';
import { Signal } from '@/components/Signal';
import {
    current,
    devices,
    deviceUpdates,
    lastRun,
    matches,
    name,
    pending,
    projects,
    proposals,
    securityUpdates,
    sorted,
    systems,
    time,
} from '@/fleet';
import type { Activity, Appliance, Fleet, Run, System, Tab, Target } from '@/types/fleet';

type Props = { fleet: Fleet; system: string | null; tab: Tab; activity: Activity[]; runs?: Run[] };

function longName(target: System) {
    return name(target).length > 10;
}

function summary(target: System) {
    if (!('online' in target)) {
        const { last, inventory } = target.report;
        const attention =
            (last && last.result !== 'success') ||
            inventory.components.some((c) => ['pending', 'blocked', 'unknown'].includes(c.status));
        return { updates: deviceUpdates(target), attention };
    }
    const { state, reboot_required } = target.report;
    const stacks = projects(target);
    const { plan, last } = state;
    const updates = pending(target) + proposals(stacks) + (target.agent_update ? 1 : 0);
    const attention =
        reboot_required ||
        !plan ||
        plan.packages.removals?.length ||
        plan.packages.held.length ||
        plan.packages.kept.length ||
        (last && last.result !== 'success') ||
        stacks.some((s) => s.services.some((service) => service.note));
    return { updates, attention };
}

function section(target: System, tab: Tab): Tab {
    if (tab === 'laeufe') return tab;
    if ('online' in target) return tab === 'agent' || tab === 'docker' || tab === 'dienste' ? tab : 'pakete';
    return tab === 'zugang' || (tab === 'sicherung' && supportsBackup(target)) ? tab : 'updates';
}

function supportsBackup(target: Appliance) {
    return ['opnsense', 'home_assistant', 'pfsense', 'openwrt'].includes(target.report.kind);
}

function connection(target: System, t: TFunction) {
    if (!('online' in target)) return devices[target.report.kind].protocol;
    return target.online ? t('common.online') : t('common.offline');
}

const DirectoryEntry = memo(function DirectoryEntry({
    target,
    selected,
    tab,
}: {
    target: System;
    selected: boolean;
    tab: Tab;
}) {
    const { t } = useTranslation();
    const { updates, attention } = summary(target);
    const running = current(target);
    return (
        <Link
            className="directory-entry"
            href={`/systeme/${target.id}/${section(target, tab)}`}
            preserveState
            preserveScroll
            aria-current={selected ? 'true' : undefined}
            title={`${name(target)} · ${target.host}`}
        >
            <span className="toolbar">
                <strong className={longName(target) ? 'line-clamp-2 leading-tight' : 'truncate'}>{name(target)}</strong>
                {running ? (
                    <span className="text-accent">
                        <Icon icon="pulse" />
                        <span className="sr-only">{running.step}</span>
                    </span>
                ) : (
                    <>
                        {!!attention && (
                            <span className="warn">
                                <Icon icon="warning" size={15} />
                                <span className="sr-only">{t('common.notes')}</span>
                            </span>
                        )}
                        {updates > 0 && (
                            <>
                                <span className="toolbar changes-count" aria-hidden="true">
                                    <Icon icon="download" size={14} />
                                    {updates}
                                </span>
                                <span className="sr-only">{t('common.changes', { count: updates })}</span>
                            </>
                        )}
                    </>
                )}
            </span>
            <small className="toolbar">
                <span className={`toolbar reachability ${'online' in target && target.online ? 'good' : ''}`}>
                    {'online' in target && <i className="dot" />}
                    {connection(target, t)}
                </span>
                <span className="host truncate" aria-hidden={!!running}>
                    {running?.step ?? target.host}
                </span>
            </small>
        </Link>
    );
});

const lanes: Tab[] = ['pakete', 'docker', 'dienste', 'agent'];

function activeLane(target: Target, tab: Tab) {
    const action = current(target)?.job.action;
    switch (action?.kind) {
        case 'agent_update':
            return 3;
        case 'compose_scan':
        case 'compose_major':
        case 'compose_update':
        case 'start_stack':
        case 'deploy':
            return 1;
        case 'inventory':
        case 'start_service':
            return 2;
        case 'maintenance':
            if (action.packages && action.docker) return -1;
            return action.docker ? 1 : 0;
        case undefined:
            return tab === 'laeufe' ? -1 : lanes.indexOf(tab);
        default:
            return 0;
    }
}

function useDirectory(filtered: System[], target: System, search: string) {
    const list = useRef<HTMLDivElement>(null);
    const [horizontal, setHorizontal] = useState(false);
    const [source, setSource] = useState<number>();
    const [before, setBefore] = useState(false);
    const [after, setAfter] = useState(false);
    useLayoutEffect(() => {
        const view = list.current!;
        if (search) {
            view.scrollLeft = 0;
            view.scrollTop = 0;
        }
        revealSelection(view);
        const resize = new ResizeObserver(() => revealSelection(view));
        resize.observe(view);
        return () => resize.disconnect();
    }, [target.id, search]);
    useLayoutEffect(() => {
        const view = list.current!;
        const selected = view.querySelector('[aria-current]');
        function position() {
            const column = getComputedStyle(view).flexDirection === 'column';
            const offset = column ? view.scrollTop : view.scrollLeft;
            const size = column ? view.clientHeight : view.clientWidth;
            setHorizontal(column);
            setBefore(offset > 1);
            setAfter(offset + size < (column ? view.scrollHeight : view.scrollWidth) - 1);
            const rect = selected?.getBoundingClientRect();
            if (!rect) return setSource(undefined);
            const box = view.getBoundingClientRect();
            const center = column ? rect.top + rect.height / 2 - box.top : rect.left + rect.width / 2 - box.left;
            // In the side rail the search field shares the height of the canvas.
            const top = column ? box.top - view.parentElement!.getBoundingClientRect().top : 0;
            setSource(center >= 10 && center <= size - 10 ? center + top : undefined);
        }
        position();
        const resize = new ResizeObserver(position);
        resize.observe(view);
        if (selected) resize.observe(selected);
        view.addEventListener('scroll', position);
        return () => {
            view.removeEventListener('scroll', position);
            resize.disconnect();
        };
    }, [target, filtered]);
    function move(direction: number) {
        const view = list.current!;
        const { width, height } = view.firstElementChild!.getBoundingClientRect();
        if (horizontal) view.scrollTop += direction * Math.floor(view.clientHeight / height) * height;
        else view.scrollLeft += direction * Math.floor(view.clientWidth / width) * width;
    }
    return { list, horizontal, source, before, after, move };
}

type Routes = { keys: Tab[]; labels: readonly (readonly [string, string, SymbolName])[]; lane: number };

function agentRoutes(target: Target, tab: Tab, t: TFunction): Routes {
    const { plan, compose } = target.report.state;
    const services = target.report.inventory?.services;
    const count = proposals(projects(target));
    const changes = pending(target);
    const packageLabel = plan?.packages.removals?.length
        ? t('common.changes', { count: changes })
        : t('common.updates', { count: changes });
    const labels = [
        [t('common.packages'), plan ? packageLabel : t('common.unchecked'), 'box'],
        [t('nav.Docker'), compose ? t('common.updates', { count }) : t('common.unchecked'), 'layers'],
        [
            t('common.services'),
            services
                ? t('overview.active', { active: services.filter((s) => s.active).length, total: services.length })
                : t('overview.noInventory'),
            'pulse',
        ],
        [
            t('common.agent'),
            target.agent_update
                ? t('common.updates', { count: 1 })
                : target.online
                  ? `v${target.report.version}`
                  : t('common.offline'),
            target.agent_update ? 'download' : 'monitor',
        ],
    ] as const;
    return { keys: lanes, labels, lane: activeLane(target, tab) };
}

function deviceRoutes(target: Appliance, tab: Tab, t: TFunction): Routes {
    const { inventory, running, last, kind } = target.report;
    const count = deviceUpdates(target);
    const unknown = inventory.components.some((c) => c.status === 'unknown');
    const keys: Tab[] = ['updates'];
    const labels: [string, string, SymbolName][] = [
        [t('device.updates'), !count && unknown ? t('common.unchecked') : t('common.updates', { count }), 'download'],
    ];
    if (supportsBackup(target)) {
        keys.push('sicherung');
        labels.push([t('device.backup'), target.backup_at ? time(target.backup_at) : t('device.none'), 'shield']);
    }
    keys.push('laeufe', 'zugang');
    labels.push(
        [t('overview.runs'), last ? time(last.finished) : t('runs.empty'), 'clock'],
        [t('device.access'), devices[kind].protocol, 'settings'],
    );
    const active = running?.job.action.kind === 'appliance_backup' ? 'sicherung' : 'updates';
    return { keys, labels, lane: keys.indexOf(running ? active : tab) };
}

function Routing({ targets, target, tab }: { targets: System[]; target: System; tab: Tab }) {
    const { t } = useTranslation();
    const [search, setSearch] = useState('');
    const query = search.trim().toLowerCase();
    const filtered = useMemo(() => targets.filter((t) => matches(t, query)), [targets, query]);
    const { list, horizontal, source, before, after, move } = useDirectory(filtered, target, search);
    const active = current(target);
    const online = 'online' in target ? target.online : !!active;
    const { keys, labels, lane } = 'online' in target ? agentRoutes(target, tab, t) : deviceRoutes(target, tab, t);
    return (
        <section className="routing" aria-label={t('overview.routing')}>
            <div className="directory">
                <div className="toolbar directory-controls">
                    <Search
                        label={t('overview.nameOrAddress')}
                        placeholder={before || after ? t('common.search') : undefined}
                        value={search}
                        onChange={setSearch}
                    />
                    {(before || after) && (
                        <div className="toolbar directory-pages">
                            <button
                                className="square"
                                aria-label={t('overview.previous')}
                                disabled={!before}
                                onClick={() => move(-1)}
                            >
                                <Icon icon="next" />
                            </button>
                            <button
                                className="square"
                                aria-label={t('overview.more')}
                                disabled={!after}
                                onClick={() => move(1)}
                            >
                                <Icon icon="next" />
                            </button>
                        </div>
                    )}
                </div>
                {(before || after) && <SkipLink to="bereiche">{t('overview.skip')}</SkipLink>}
                <div
                    className={filtered.some(longName) ? 'directory-list long-names' : 'directory-list'}
                    ref={list}
                    scroll-region=""
                >
                    {filtered.map((t) => (
                        <DirectoryEntry key={t.id} target={t} selected={t === target} tab={tab} />
                    ))}
                    {!filtered.length && <p role="status">{t('overview.noMatches')}</p>}
                </div>
            </div>
            <div className="route-signal">
                {source === undefined && (
                    <div className="toolbar signal-source">
                        <small>{t('overview.selected')}</small>
                        <strong className="truncate">{name(target)}</strong>
                        <small className={online ? 'good' : ''}>{connection(target, t)}</small>
                    </div>
                )}
                <Signal
                    horizontal={horizontal}
                    source={source}
                    online={online}
                    lane={lane}
                    count={keys.length}
                    active={!!active}
                />
            </div>
            <nav id="bereiche" aria-label={t('overview.sections', { name: name(target) })} className="routes">
                {keys.map((key, index) => (
                    <Link
                        key={key}
                        href={`/systeme/${target.id}/${key}`}
                        preserveState
                        preserveScroll
                        aria-current={tab === key ? 'page' : undefined}
                        className={index === lane ? 'lit' : ''}
                    >
                        <Icon icon={labels[index][2]} size={21} />
                        <span>
                            <strong>{labels[index][0]}</strong>
                            <small>
                                {index === lane && active
                                    ? online
                                        ? t('overview.running')
                                        : active.job.action.kind === 'agent_update'
                                          ? t('agent.restarting')
                                          : t('overview.interrupted')
                                    : labels[index][1]}
                            </small>
                        </span>
                    </Link>
                ))}
            </nav>
        </section>
    );
}

function Stats({ targets, appliances }: Pick<Fleet, 'targets' | 'appliances'>) {
    const { t } = useTranslation();
    const open = targets.flatMap((t) => t.report.state.plan?.packages.updates ?? []);
    const unchecked = targets.filter((t) => !t.report.state.plan).length;
    return (
        <div className="page-meta">
            {targets.length > 0 && (
                <span className="toolbar">
                    <i className="dot good" />
                    {t('overview.online', {
                        online: targets.filter((target) => target.online).length,
                        total: targets.length,
                    })}
                </span>
            )}
            {appliances.length > 0 && <span>{t('device.count', { count: appliances.length })}</span>}
            {unchecked < targets.length && (
                <>
                    <span>{t('overview.aptUpdates', { count: open.length })}</span>
                    <span className={`toolbar ${open.some((pkg) => pkg.security) ? 'warn' : ''}`}>
                        <Icon icon="shield" size={15} />
                        {securityUpdates(open)}
                    </span>
                </>
            )}
            {unchecked > 0 && <span>{t('overview.unchecked', { count: unchecked })}</span>}
        </div>
    );
}

export default function Overview({ fleet, system, tab: requested, activity, runs = [] }: Props) {
    const { t } = useTranslation();
    const targets = useMemo(() => sorted(systems(fleet)), [fleet, t]);
    const target = system ? targets.find((t) => t.id === system) : targets[0];
    if (!targets.length)
        return (
            <main id="content" className="first-run">
                <Head title={t('nav.Overview')} />
                <div>
                    <span className="eyebrow">
                        {t('overview.controller')} · v{fleet.central.version}
                    </span>
                    <h1>{t('overview.first')}</h1>
                    <p>{t('overview.intro')}</p>
                    <Enrollment central={fleet.central} />
                </div>
                <div className="route-signal">
                    <Signal lane={3} />
                </div>
            </main>
        );
    if (!target)
        return (
            <main id="content">
                <Head title={t('common.noSystem')} />
                <Empty icon="database" title={t('common.noSystem')}>
                    <Link href="/" className="button">
                        {t('common.allSystems')}
                    </Link>
                </Empty>
            </main>
        );
    const last = lastRun(target);
    const tab = section(target, requested);
    return (
        <main id="content" className="overview">
            <Head title={system ? name(target) : t('nav.Overview')} />
            <div className="page-title between">
                <h1>{t('nav.Overview')}</h1>
                <Stats targets={fleet.targets} appliances={fleet.appliances} />
                <Enrollment central={fleet.central} />
            </div>
            <Routing targets={targets} target={target} tab={tab} />
            <div className="workspace">
                <aside className="metadata">
                    <div className="identity">
                        <span className={`eyebrow ${'online' in target && target.online ? 'good' : ''}`}>
                            {connection(target, t)}
                        </span>
                        <h2>{name(target)}</h2>
                        <code>{target.host}</code>
                        <p>
                            {'online' in target
                                ? `${target.report.os} · ${target.report.arch}`
                                : devices[target.report.kind].name}
                        </p>
                    </div>
                    {'online' in target && (
                        <Link
                            href={`/systeme/${target.id}/laeufe`}
                            preserveState
                            preserveScroll
                            className="last-run between"
                            aria-current={tab === 'laeufe' ? 'page' : undefined}
                        >
                            <span>
                                {t('overview.runs')}
                                <small className="block">
                                    {last ? t('overview.last', { time: time(last.finished) }) : t('runs.empty')}
                                </small>
                            </span>
                            <Icon icon="clock" />
                        </Link>
                    )}
                    <ActivityChart activity={activity} />
                </aside>
                <div className="work" key={target.id}>
                    {'online' in target ? (
                        <>
                            <Transmission
                                target={target}
                                showLast={
                                    tab === 'laeufe' ||
                                    (tab === 'agent' &&
                                        last?.progress.job.action.kind === 'agent_update' &&
                                        last.result === 'success')
                                }
                            />
                            <TargetNotes target={target} />
                            {tab === 'pakete' && <Apt target={target} policy={fleet.automation.apt} />}
                            {tab === 'dienste' && <Services target={target} />}
                            {tab === 'agent' && <Agent target={target} />}
                            {tab === 'docker' && <Compose target={target} />}
                        </>
                    ) : (
                        <AppliancePanel device={target} tab={tab} revision={fleet.config_revision} />
                    )}
                    {tab === 'laeufe' && (
                        <>
                            <h2>{t('overview.recent')}</h2>
                            <Runs runs={runs.filter((run) => run.target === target.id)} />
                        </>
                    )}
                </div>
            </div>
        </main>
    );
}
