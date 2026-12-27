import { Head, Link } from '@inertiajs/react';
import { memo, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { Apt, Services } from '@/components/Apt';
import { Compose } from '@/components/Compose';
import { Empty, revealSelection, Search, SkipLink } from '@/components/Controls';
import { Enrollment } from '@/components/Enrollment';
import { Icon } from '@/components/Icon';
import { Agent, TargetNotes, Transmission } from '@/components/Operations';
import { ActivityChart, Runs } from '@/components/Runs';
import { Signal, type Port } from '@/components/Signal';
import { current, matches, name, pending, projects, proposals, securityUpdates, sorted, time } from '@/fleet';
import type { Activity, Fleet, Run, Tab, Target } from '@/types/fleet';

type Props = { fleet: Fleet; system: string | null; tab: Tab; activity: Activity[]; runs?: Run[] };

function longName(target: Target) {
    return name(target).length > 10;
}

const DirectoryEntry = memo(function DirectoryEntry({
    target,
    selected,
    tab,
}: {
    target: Target;
    selected: boolean;
    tab: Tab;
}) {
    const { state, reboot_required } = target.report;
    const stacks = projects(target);
    const { plan, last } = state;
    const updates = pending(target) + proposals(stacks);
    const attention =
        reboot_required ||
        !plan ||
        plan.packages.removals?.length ||
        plan.packages.held.length ||
        plan.packages.kept.length ||
        (last && last.result !== 'success') ||
        stacks.some((s) => s.services.some((service) => service.note));
    const running = current(target);
    return (
        <Link
            className="directory-entry"
            href={`/systeme/${target.id}/${tab}`}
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
                        {attention && (
                            <span className="warn">
                                <Icon icon="warning" size={15} />
                                <span className="sr-only">Hinweise</span>
                            </span>
                        )}
                        {updates > 0 && (
                            <>
                                <span className="toolbar changes-count" aria-hidden="true">
                                    <Icon icon="download" size={14} />
                                    {updates}
                                </span>
                                <span className="sr-only">
                                    {updates} {updates === 1 ? 'Änderung' : 'Änderungen'}
                                </span>
                            </>
                        )}
                    </>
                )}
            </span>
            <small className="toolbar">
                <span className={`toolbar reachability ${target.online ? 'good' : ''}`}>
                    <i className="dot" />
                    {target.online ? 'Online' : 'Offline'}
                </span>
                <span className="host truncate" aria-hidden={!!running}>
                    {running?.step ?? target.host}
                </span>
            </small>
        </Link>
    );
});

const lanes = ['pakete', 'docker', 'dienste', 'agent'] as const;

function activeLane(target: Target, tab: Tab) {
    const action = current(target)?.job.action;
    switch (action?.kind) {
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

function useDirectory(filtered: Target[], target: Target, search: string) {
    const list = useRef<HTMLDivElement>(null);
    const [ports, setPorts] = useState<Port[]>([]);
    const [before, setBefore] = useState(false);
    const [after, setAfter] = useState(false);
    useLayoutEffect(() => {
        const view = list.current!;
        if (search) view.scrollLeft = 0;
        revealSelection(view);
        const resize = new ResizeObserver(() => revealSelection(view));
        resize.observe(view);
        return () => resize.disconnect();
    }, [target.id, search]);
    useLayoutEffect(() => {
        const view = list.current!;
        function position() {
            const left = Math.max(0, view.scrollLeft);
            const visible = view.clientWidth;
            setBefore(left > 1);
            setAfter(left + visible < view.scrollWidth - 1);
            // Only the visible entries have a socket, even for a fleet of hundreds.
            const width = view.firstElementChild!.getBoundingClientRect().width;
            const next: Port[] = [];
            for (let i = Math.floor(left / width); i < filtered.length; i++) {
                const x = (i + 0.5) * width - left;
                if (x > visible) break;
                if (x >= 0) next.push({ index: i, x, online: filtered[i].online, selected: filtered[i] === target });
            }
            setPorts((prev) =>
                prev.length === next.length &&
                prev.every(
                    (p, i) =>
                        p.index === next[i].index &&
                        p.x === next[i].x &&
                        p.online === next[i].online &&
                        p.selected === next[i].selected,
                )
                    ? prev
                    : next,
            );
        }
        position();
        const resize = new ResizeObserver(position);
        resize.observe(view);
        view.addEventListener('scroll', position);
        return () => {
            view.removeEventListener('scroll', position);
            resize.disconnect();
        };
    }, [target, filtered]);
    function move(direction: number) {
        const view = list.current!;
        const width = view.firstElementChild!.getBoundingClientRect().width;
        view.scrollLeft += direction * Math.floor(view.clientWidth / width) * width;
    }
    return { list, ports, before, after, move };
}

function Routing({
    targets,
    target,
    tab,
    central,
}: {
    targets: Target[];
    target: Target;
    tab: Tab;
    central: Fleet['central'];
}) {
    const [search, setSearch] = useState('');
    const query = search.trim().toLowerCase();
    const filtered = useMemo(() => targets.filter((t) => matches(t, query)), [targets, query]);
    const { list, ports, before, after, move } = useDirectory(filtered, target, search);
    const { plan, compose } = target.report.state;
    const services = target.report.inventory?.services;
    const count = proposals(projects(target));
    const active = current(target);
    const changes = pending(target);
    const packageLabel = plan?.packages.removals?.length
        ? changes === 1
            ? 'Änderung'
            : 'Änderungen'
        : changes === 1
          ? 'Update'
          : 'Updates';
    const labels = [
        ['Pakete', plan ? `${changes} ${packageLabel}` : 'Ungeprüft', 'box'],
        ['Docker', compose ? `${count} ${count === 1 ? 'Update' : 'Updates'}` : 'Ungeprüft', 'layers'],
        [
            'Dienste',
            services ? `${services.filter((s) => s.active).length}/${services.length} aktiv` : 'Kein Bestand',
            'pulse',
        ],
        ['Agent', target.online ? `v${target.report.version}` : 'Offline', 'monitor'],
    ] as const;
    const lane = activeLane(target, tab);
    return (
        <section className="routing" aria-label="System und Bereich wählen">
            <div className="page-title between">
                <h1>Systeme</h1>
                <Stats targets={targets} />
                <div className="toolbar directory-controls">
                    <Search label="Name oder Adresse" value={search} onChange={setSearch} />
                    {(before || after) && (
                        <>
                            <button
                                className="square"
                                aria-label="Vorherige Systeme"
                                disabled={!before}
                                onClick={() => move(-1)}
                            >
                                <Icon icon="next" />
                            </button>
                            <button
                                className="square"
                                aria-label="Weitere Systeme"
                                disabled={!after}
                                onClick={() => move(1)}
                            >
                                <Icon icon="next" />
                            </button>
                        </>
                    )}
                </div>
                <Enrollment central={central} />
            </div>
            {(before || after) && <SkipLink to="bereiche">Systemliste überspringen</SkipLink>}
            <div
                className={filtered.some(longName) ? 'directory-list long-names' : 'directory-list'}
                ref={list}
                scroll-region=""
            >
                {filtered.map((t) => (
                    <DirectoryEntry key={t.id} target={t} selected={t === target} tab={tab} />
                ))}
                {!filtered.length && <p role="status">Kein System gefunden.</p>}
            </div>
            <div className="route-signal">
                <Signal ports={ports} online={target.online} lane={lane} active={!!active} />
            </div>
            <nav id="bereiche" aria-label="Bereiche" className="routes">
                {lanes.map((key, index) => (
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
                                    ? target.online
                                        ? 'Auftrag läuft'
                                        : 'Unterbrochen'
                                    : labels[index][1]}
                            </small>
                        </span>
                    </Link>
                ))}
            </nav>
        </section>
    );
}

function Stats({ targets }: { targets: Target[] }) {
    const open = targets.flatMap((t) => t.report.state.plan?.packages.updates ?? []);
    const unchecked = targets.filter((t) => !t.report.state.plan).length;
    return (
        <div className="page-meta">
            <span className="toolbar">
                <i className="dot good" />
                {targets.filter((t) => t.online).length}/{targets.length} online
            </span>
            {unchecked < targets.length && (
                <>
                    <span>
                        {open.length} {open.length === 1 ? 'APT-Update' : 'APT-Updates'}
                    </span>
                    <span className={`toolbar ${open.some((pkg) => pkg.security) ? 'warn' : ''}`}>
                        <Icon icon="shield" size={15} />
                        {securityUpdates(open)}
                    </span>
                </>
            )}
            {unchecked > 0 && <span>{unchecked} ungeprüft</span>}
        </div>
    );
}

export default function Overview({ fleet, system, tab, activity, runs = [] }: Props) {
    const targets = sorted(fleet.targets);
    const target = system ? targets.find((t) => t.id === system) : targets[0];
    if (!targets.length)
        return (
            <main id="content" className="first-run">
                <Head title="Systeme" />
                <div>
                    <span className="eyebrow">Zentrale · v{fleet.central.version}</span>
                    <h1>Erstes System verbinden</h1>
                    <p>
                        Installiere den Agenten auf Debian, Ubuntu, Proxmox VE oder Raspberry Pi OS. Er prüft die Pakete
                        direkt nach dem Start. Du entscheidest, wann er Updates installiert.
                    </p>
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
                <Head title="System nicht gefunden" />
                <Empty icon="database" title="System nicht gefunden">
                    <Link href="/" className="button">
                        Alle Systeme
                    </Link>
                </Empty>
            </main>
        );
    const { last } = target.report.state;
    return (
        <main id="content" className="overview">
            <Head title={system ? name(target) : 'Systeme'} />
            <Routing targets={targets} target={target} tab={tab} central={fleet.central} />
            <div className="workspace">
                <aside className="metadata">
                    <div className="identity">
                        <span className={`eyebrow ${target.online ? 'good' : ''}`}>
                            {target.online ? 'Online' : 'Offline'}
                        </span>
                        <h2>{name(target)}</h2>
                        <code>{target.host}</code>
                        <p>
                            {target.report.os} · {target.report.arch}
                        </p>
                    </div>
                    <Link
                        href={`/systeme/${target.id}/laeufe`}
                        preserveState
                        preserveScroll
                        className="last-run between"
                        aria-current={tab === 'laeufe' ? 'page' : undefined}
                    >
                        <span>
                            Läufe
                            <small className="block">
                                {last ? `Zuletzt: ${time(last.finished)}` : 'Noch kein Lauf'}
                            </small>
                        </span>
                        <Icon icon="clock" />
                    </Link>
                    <ActivityChart activity={activity} />
                </aside>
                <div className="work" key={target.id}>
                    <Transmission target={target} showLast={tab === 'laeufe'} />
                    <TargetNotes target={target} />
                    {tab === 'pakete' && <Apt target={target} policy={fleet.automation.apt} />}
                    {tab === 'dienste' && <Services target={target} />}
                    {tab === 'agent' && <Agent target={target} />}
                    {tab === 'docker' && <Compose target={target} />}
                    {tab === 'laeufe' && (
                        <>
                            <h2>Läufe · letzte 30 Tage</h2>
                            <Runs runs={runs.filter((run) => run.target === target.id)} />
                        </>
                    )}
                </div>
            </div>
        </main>
    );
}
