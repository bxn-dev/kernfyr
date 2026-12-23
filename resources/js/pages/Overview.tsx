import { Head, Link } from '@inertiajs/react';
import { useLayoutEffect, useRef, useState } from 'react';
import { Apt, Services } from '@/components/Apt';
import { Compose } from '@/components/Compose';
import { Empty, revealSelection, Search } from '@/components/Controls';
import { Enrollment } from '@/components/Enrollment';
import { Icon } from '@/components/Icon';
import { Agent, TargetNotes, Transmission } from '@/components/Operations';
import { ActivityChart, Runs } from '@/components/Runs';
import { Signal } from '@/components/Signal';
import { current, matches, name, pending, projects, proposals, securityUpdates, sorted, time } from '@/fleet';
import type { Activity, Fleet, Run, Tab, Target } from '@/types/fleet';

type Props = { fleet: Fleet; system: string | null; tab: Tab; activity: Activity[]; runs?: Run[] };

function DirectoryEntry({ target, selected, tab }: { target: Target; selected: boolean; tab: Tab }) {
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
        >
            <i className={`dot ${target.online ? 'good' : ''}`} title={target.online ? 'Online' : 'Offline'} />
            <span className="min-w-0">
                <strong className="block truncate">{name(target)}</strong>
                <small className="block truncate">
                    {!target.online ? 'Offline · ' : ''}
                    {running?.step ?? target.host}
                </small>
            </span>
            {running ? (
                <span className="text-accent">
                    <Icon icon="pulse" />
                </span>
            ) : (
                <span className="toolbar">
                    {attention && (
                        <span className="warn">
                            <Icon icon="warning" size={15} />
                            <span className="sr-only">Hinweise</span>
                        </span>
                    )}
                    {updates > 0 && (
                        <span className="mono">
                            {updates}
                            <span className="sr-only">{updates === 1 ? ' Änderung' : ' Änderungen'}</span>
                        </span>
                    )}
                </span>
            )}
        </Link>
    );
}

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
            return action.packages && action.docker ? 3 : action.docker ? 1 : 0;
        case undefined:
            return tab === 'laeufe' ? 3 : lanes.indexOf(tab);
        default:
            return 0;
    }
}

function Routing({ targets, target, tab }: { targets: Target[]; target: Target; tab: Tab }) {
    const [search, setSearch] = useState('');
    const list = useRef<HTMLDivElement>(null);
    const [source, setSource] = useState(148);
    const filtered = targets.filter((t) => matches(t, search.trim().toLowerCase()));
    useLayoutEffect(() => {
        revealSelection(list.current!);
    }, [target.id, search]);
    useLayoutEffect(() => {
        const view = list.current!;
        function position() {
            const node = view.querySelector('[aria-current]');
            if (!node) return setSource(148);
            const { top, height } = node.getBoundingClientRect();
            const box = view.parentElement!.getBoundingClientRect();
            setSource(Math.max(8, Math.min(288, Math.round((296 * (top + height / 2 - box.top)) / box.height))));
        }
        position();
        const resize = new ResizeObserver(position);
        resize.observe(view);
        view.addEventListener('scroll', position);
        return () => {
            view.removeEventListener('scroll', position);
            resize.disconnect();
        };
    }, [target.id, search, targets]);
    const { plan, compose } = target.report.state;
    const services = target.report.inventory?.services;
    const count = proposals(projects(target));
    const active = current(target);
    const changes = pending(target);
    const labels = [
        ['Pakete', plan ? `${changes} ${changes === 1 ? 'Änderung' : 'Änderungen'}` : 'Ungeprüft'],
        ['Docker', compose ? `${count} ${count === 1 ? 'Update' : 'Updates'}` : 'Ungeprüft'],
        ['Dienste', services ? `${services.filter((s) => s.active).length}/${services.length} aktiv` : 'Kein Bestand'],
        ['Agent', target.online ? `v${target.report.version}` : 'Offline'],
    ];
    const lane = activeLane(target, tab);
    return (
        <section className="routing" aria-label="System und Bereich wählen">
            <div className="directory">
                <Search label="Name oder Adresse" value={search} onChange={setSearch} />
                <div className="directory-list" ref={list} scroll-region="">
                    {filtered.map((t) => (
                        <DirectoryEntry key={t.id} target={t} selected={t === target} tab={tab} />
                    ))}
                    {!filtered.length && <p>Kein System gefunden.</p>}
                </div>
            </div>
            <div className="route-signal">
                <Signal source={source} lane={lane} active={target.online && !!active} />
            </div>
            <nav aria-label="Bereiche" className="routes">
                {lanes.map((key, index) => (
                    <Link
                        key={key}
                        href={`/systeme/${target.id}/${key}`}
                        preserveState
                        preserveScroll
                        aria-current={tab === key ? 'page' : undefined}
                        className={index === lane ? 'lit' : ''}
                    >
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
                        <Icon icon="next" size={15} />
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
            <div className="page-title between">
                <h1>Systeme</h1>
                <Stats targets={targets} />
                <Enrollment central={fleet.central} />
            </div>
            <Routing targets={targets} target={target} tab={tab} />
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
