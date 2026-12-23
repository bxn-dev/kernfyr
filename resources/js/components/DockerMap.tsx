import { Link } from '@inertiajs/react';
import { useLayoutEffect, useRef, useState } from 'react';
import { busy, containers, current, matches, name, proposals, sorted } from '@/fleet';
import type { Stack, Target } from '@/types/fleet';
import { stackPath } from './Compose';
import { revealSelection } from './Controls';
import { Icon } from './Icon';

type Machine = { target: Target; stacks: Stack[]; total: number };

function topology(targets: Target[], previous: Machine[] = []) {
    // The agent withdraws the plan while refreshing it. Retain the branches
    // only on the map; the inspector always acts on the current report.
    const known = new Map(previous.map(({ target, stacks }) => [target.id, stacks]));
    const machines = sorted(targets).map((target) => {
        const { compose, running } = target.report.state;
        const stacks = compose?.projects ?? (running && known.get(target.id)) ?? [];
        return { target, stacks, total: stacks.length };
    });
    return { targets, machines };
}

export function useDockerMap(targets: Target[], search: string) {
    const [map, setMap] = useState(() => topology(targets));
    if (map.targets !== targets) setMap(topology(targets, map.machines));
    const term = search.trim().toLowerCase();
    const machines = map.machines.flatMap((machine) => {
        if (matches(machine.target, term)) return [machine];
        const stacks = machine.stacks.filter(
            (s) =>
                s.name.toLowerCase().includes(term) ||
                s.services.some((service) => `${service.name} ${service.image}`.toLowerCase().includes(term)),
        );
        return stacks.length ? [{ ...machine, stacks }] : [];
    });
    const stackCount = map.machines.reduce((count, m) => count + m.total, 0);
    return { machines, stackCount };
}

// Coordinates are in unscaled canvas pixels. Only the longest branch in each
// row determines where the next set of hosts begins.
const spacing = 252;
const hostHeight = 78;
const pitch = 77;

function arrange(machines: Machine[]) {
    const columns = machines.length <= 6 ? machines.length : Math.ceil(Math.sqrt(machines.length * 1.65));
    const width = columns * spacing + 44;
    const nodes = [];
    let y = 136;
    for (let i = 0; i < machines.length; i += columns) {
        const row = machines.slice(i, i + columns);
        for (const [j, machine] of row.entries()) {
            const x = width / 2 + (j - (row.length - 1) / 2) * spacing;
            nodes.push({ ...machine, x, y });
        }
        y += hostHeight + 112 + Math.max(1, ...row.map((m) => m.stacks.length)) * pitch;
    }
    return { width, height: y - 78, nodes };
}

function branch(root: number, x: number, y: number, n: number) {
    const from =
        y === 136
            ? `M${root + n},64`
            : `M${root + n},64 C${root},100 ${14 + n},70 ${14 + n},128 V${y - 84} Q${14 + n},${y - 48} ${50 + n},${y - 48}`;
    const origin = y === 136 ? root : 50;
    return `${from} C${origin + n},${y - 21 + n} ${x + n},${y - 55 + n} ${x + n},${y}`;
}

function Circuit({
    root,
    x,
    y,
    selected,
    running,
}: {
    root: number;
    x: number;
    y: number;
    selected: boolean;
    running: boolean;
}) {
    const path = branch(root, x, y, 0);
    return (
        <g className={running || selected ? 'lit' : ''}>
            <path
                d={[-5, -3, -1, 1, 3, 5].map((n) => branch(root, x, y, n)).join('')}
                strokeWidth=".75"
                opacity=".55"
            />
            <path d={path} />
            {running && <path d={path} className="packet" pathLength="100" stroke="#ffe8cb" strokeWidth="2" />}
            <circle cx={x} cy={y - 4} r="3" fill="currentColor" />
        </g>
    );
}

function runningStack(target: Target, stack: Stack) {
    if (!target.online) return false;
    const action = current(target)?.job.action;
    if (!action) return false;
    if ('project' in action) return action.project === stack.name;
    return 'plan' in action && stack.updates.some((u) => u.id === action.plan);
}

function Column({
    machine,
    selected,
    project,
}: {
    machine: ReturnType<typeof arrange>['nodes'][number];
    selected: boolean;
    project: string | null;
}) {
    const { x, y, target, stacks, total } = machine;
    const active = target.online && busy(target);
    const state = target.online ? (active ? 'Läuft' : 'Online') : 'Offline';
    const hint = !target.report.compose_supported
        ? 'Agent aktualisieren'
        : target.report.state.compose
          ? 'Keine Stacks'
          : 'Noch nicht geprüft';
    return (
        <div className="branch" style={{ left: x - 112, top: y }}>
            <Link
                href={`/docker/${target.id}`}
                preserveState
                preserveScroll
                className={`machine node ${selected ? 'selected' : ''}`}
                aria-current={selected && !project ? 'page' : undefined}
            >
                <span className="node-top">
                    <span className={`toolbar ${active ? 'text-accent' : target.online ? 'good' : ''}`}>
                        <i className="dot" />
                        {state}
                    </span>
                    <span>
                        {total} {total === 1 ? 'Stack' : 'Stacks'}
                    </span>
                </span>
                <span className="toolbar">
                    <Icon icon="database" />
                    <strong className="truncate" title={name(target)}>
                        {name(target)}
                    </strong>
                </span>
            </Link>
            {!stacks.length && <span className="no-stacks">{hint}</span>}
            {stacks.map((stack, index) => {
                const { running, count } = containers(stack);
                const updates = proposals([stack]);
                const chosen = selected && stack.name === project;
                const sending = runningStack(target, stack);
                const height = 47 + index * pitch;
                const strand = `M14,0 V${height - 13} Q14,${height} 27,${height} H34`;
                return (
                    <div className={`twig ${chosen || sending ? 'lit' : ''}`} key={stack.name}>
                        <svg aria-hidden="true" width="36" height={height + 5} style={{ top: hostHeight }}>
                            <path d={strand} />
                            <circle cx="32" cy={height} r="2" fill="currentColor" />
                            {sending && (
                                <path d={strand} className="packet" pathLength="100" stroke="#ffe8cb" strokeWidth="2" />
                            )}
                        </svg>
                        <Link
                            className={`stack node ${chosen ? 'selected' : ''}`}
                            href={stackPath(target, stack.name)}
                            preserveScroll
                            preserveState
                            aria-current={chosen ? 'page' : undefined}
                        >
                            <span className="toolbar">
                                <Icon icon="layers" size={16} />
                                <strong className="truncate" title={stack.name}>
                                    {stack.name}
                                </strong>
                            </span>
                            <span className="node-bottom">
                                {target.report.state.compose ? (
                                    <span className={running < count ? 'warn' : ''}>
                                        {running}/{count} aktiv
                                    </span>
                                ) : (
                                    <span>Letzter Stand</span>
                                )}
                                {sending ? (
                                    <span className="text-accent">Läuft</span>
                                ) : (
                                    target.report.state.compose &&
                                    updates > 0 && (
                                        <span className="warn">
                                            {updates} {updates === 1 ? 'Update' : 'Updates'}
                                        </span>
                                    )
                                )}
                            </span>
                        </Link>
                    </div>
                );
            })}
        </div>
    );
}

type Drag = { x: number; y: number; left: number; top: number };

export function DockerMap({
    machines,
    system,
    project,
}: {
    machines: Machine[];
    system: string | null;
    project: string | null;
}) {
    const viewport = useRef<HTMLDivElement>(null);
    const drag = useRef<Drag>(null);
    const [bounds, setBounds] = useState({ width: 0, height: 0 });
    const [zoom, setZoom] = useState<number | 'fit'>();
    const { width, height, nodes } = arrange(machines);
    const fit = bounds.width ? Math.min((bounds.width - 14) / width, (bounds.height - 14) / height, 1.2) : 1;
    const scale = zoom === 'fit' ? fit : (zoom ?? Math.max(0.8, Math.min(1, fit)));
    useLayoutEffect(() => {
        const view = viewport.current!;
        function measure() {
            setBounds({ width: view.clientWidth, height: view.clientHeight });
        }
        const resize = new ResizeObserver(measure);
        measure();
        resize.observe(view);
        return () => resize.disconnect();
    }, []);

    useLayoutEffect(() => {
        revealSelection(viewport.current!);
    }, [system, project, width, height, scale, bounds.width, bounds.height]);

    return (
        <section className="map" aria-label="Docker-Karte">
            <div className="map-caption between">
                <div className="map-controls" role="group" aria-label="Kartenzoom">
                    <button
                        className="plain square"
                        aria-label="Verkleinern"
                        disabled={scale <= 0.25}
                        onClick={() => setZoom(Math.max(0.25, scale - 0.15))}
                    >
                        <Icon icon="minus" />
                    </button>
                    <button
                        className="plain mono"
                        aria-label="Originalgröße"
                        title="Originalgröße"
                        onClick={() => setZoom(1)}
                    >
                        {Math.round(scale * 100)} %
                    </button>
                    <button
                        className="plain square"
                        aria-label="Vergrößern"
                        disabled={scale >= 1.75}
                        onClick={() => setZoom(Math.min(1.75, scale + 0.15))}
                    >
                        <Icon icon="plus" />
                    </button>
                    <button
                        className="plain square"
                        aria-label="Alle einpassen"
                        title="Alle einpassen"
                        onClick={() => setZoom('fit')}
                    >
                        <Icon icon="fit" />
                    </button>
                </div>
                <span>Wähle eine Maschine oder einen Stack für Details.</span>
                <span className="toolbar">
                    <i className="dot good" />
                    Online <i className="dot text-accent" />
                    Auftrag oder Auswahl
                </span>
            </div>
            <div
                className="viewport"
                ref={viewport}
                scroll-region=""
                role="region"
                aria-label="Maschinen und Stacks"
                tabIndex={0}
                onPointerDown={(e) => {
                    if (e.pointerType === 'touch' || e.button !== 0 || (e.target as Element).closest('a')) return;
                    const view = e.currentTarget;
                    view.setPointerCapture(e.pointerId);
                    drag.current = { x: e.clientX, y: e.clientY, left: view.scrollLeft, top: view.scrollTop };
                }}
                onPointerMove={(e) => {
                    if (!drag.current || !e.currentTarget.hasPointerCapture(e.pointerId)) return;
                    const { x, y, left, top } = drag.current;
                    e.currentTarget.scrollTo(left + x - e.clientX, top + y - e.clientY);
                }}
                onLostPointerCapture={() => {
                    drag.current = null;
                }}
            >
                <div className="chart" style={{ width: width * scale, height: height * scale }}>
                    <div className="diagram" style={{ width, height, transform: `scale(${scale})` }}>
                        <svg width={width} height={height} className="circuits" aria-hidden="true">
                            {nodes.map(({ x, y, target }) => (
                                <Circuit
                                    key={target.id}
                                    root={width / 2}
                                    x={x}
                                    y={y}
                                    selected={system === target.id}
                                    running={busy(target) && target.online}
                                />
                            ))}
                        </svg>
                        <div className="hub">
                            <img src="/kernfyr.svg" width="23" height="23" alt="" />
                            Zentrale
                        </div>
                        {nodes.map((machine) => (
                            <Column
                                key={machine.target.id}
                                machine={machine}
                                selected={system === machine.target.id}
                                project={project}
                            />
                        ))}
                    </div>
                </div>
            </div>
        </section>
    );
}
