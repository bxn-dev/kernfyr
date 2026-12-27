import { Head, Link } from '@inertiajs/react';
import { useMemo, useState, type ReactNode } from 'react';
import { stackPath } from '@/components/Compose';
import { Dialog, Empty, Search, SkipLink } from '@/components/Controls';
import { Enrollment } from '@/components/Enrollment';
import { Icon } from '@/components/Icon';
import { containers, matchesStack, name, projects, sorted, time } from '@/fleet';
import type { Fleet, Stack, Target } from '@/types/fleet';

function inventory(targets: Target[]) {
    const packages = new Map<string, Target[]>();
    for (const target of targets) {
        for (const pkg of target.report.inventory?.packages ?? []) {
            const systems = packages.get(pkg);
            if (systems) systems.push(target);
            else packages.set(pkg, [target]);
        }
    }
    const stacks = targets.flatMap((target) => projects(target).map((stack) => ({ target, stack })));
    return {
        packages: [...packages].sort(([a], [b]) => a.localeCompare(b, 'de')),
        stacks: stacks.sort((a, b) => a.stack.name.localeCompare(b.stack.name, 'de')),
    };
}

function checked({ report }: Target, docker: boolean) {
    if (docker) return report.state.compose?.checked;
    if (report.inventory?.packages) return report.inventory.checked;
}

function Systems({ targets, docker = false }: { targets: Target[]; docker?: boolean }) {
    return (
        <div className="inventory-systems">
            {targets.map((target) => {
                const date = checked(target, docker);
                return (
                    <Link
                        key={target.id}
                        className="inventory-row"
                        href={`/systeme/${target.id}/${docker ? 'docker' : 'pakete'}`}
                    >
                        <span>
                            <strong>{name(target)}</strong>
                            <small className="block">{target.host}</small>
                        </span>
                        <span className="text-right">
                            <small className={target.online ? 'good' : ''}>
                                {target.online ? 'Online' : 'Offline'}
                            </small>
                            {date !== undefined ? (
                                <small className="block">Stand: {time(date)}</small>
                            ) : (
                                <small className="block warn">{docker ? 'Keine Stackliste' : 'Keine Paketliste'}</small>
                            )}
                        </span>
                        <Icon icon="arrow" />
                    </Link>
                );
            })}
        </div>
    );
}

function PackageRow({ pkg, systems }: { pkg: string; systems: Target[] }) {
    const [expanded, setExpanded] = useState(false);
    return (
        <>
            <button className="inventory-row" aria-expanded={expanded} onClick={() => setExpanded(!expanded)}>
                <strong>{pkg}</strong>
                <small className="truncate">
                    {systems.length > 3 ? `${systems.length} Systeme` : systems.map(name).join(' · ')}
                </small>
                <Icon icon="next" />
            </button>
            {expanded && <Systems targets={systems} />}
        </>
    );
}

function StackRow({ target, stack }: { target: Target; stack: Stack }) {
    const { running, count } = containers(stack);
    return (
        <Link className="inventory-row" href={stackPath(target, stack.name)}>
            <span>
                <strong>{stack.name}</strong>
                <small className="block truncate">{stack.services.map((s) => s.image).join(' · ')}</small>
            </span>
            <span className="text-right">
                {name(target)}
                <small className={running < count && target.online ? 'block warn' : 'block'}>
                    {target.online ? `${running}/${count} aktiv` : 'Offline'}
                </small>
            </span>
            <Icon icon="arrow" />
        </Link>
    );
}

function Catalog<T>({
    targets,
    docker = false,
    items,
    searching,
    children,
}: {
    targets: Target[];
    docker?: boolean;
    items: T[];
    searching: boolean;
    children: (item: T) => ReactNode;
}) {
    const [limit, setLimit] = useState(100);
    const [showSystems, setShowSystems] = useState(false);
    const available = targets.filter((t) => checked(t, docker) !== undefined).length;
    const title = docker ? 'Docker-Stacks' : 'Pakete';
    return (
        <section id={docker ? 'stacks' : 'pakete'} aria-label={title} scroll-region="">
            <div className="between inventory-heading">
                <h2 className="toolbar">
                    <Icon icon={docker ? 'layers' : 'box'} size={21} />
                    {title} <small>{items.length}</small>
                </h2>
                <button
                    className={`plain small ${available < targets.length ? 'warn' : ''}`}
                    title="Datenstand pro System"
                    aria-haspopup="dialog"
                    onClick={() => setShowSystems(true)}
                >
                    {available}/{targets.length} {targets.length === 1 ? 'System' : 'Systeme'}
                    <span className="sr-only">mit {docker ? 'Stackliste' : 'Paketliste'} · Datenstand anzeigen</span>
                    <Icon icon="next" size={15} />
                </button>
            </div>
            {showSystems && (
                <Dialog title={`${title} · Datenstand`} close={() => setShowSystems(false)}>
                    <Systems targets={targets} docker={docker} />
                </Dialog>
            )}
            {items.slice(0, limit).map(children)}
            {items.length > limit && (
                <button className="plain more" onClick={() => setLimit(limit + 100)}>
                    Mehr anzeigen · {limit} von {items.length}
                </button>
            )}
            {!items.length && (
                <p>
                    {!available
                        ? 'Noch keine Bestandsdaten verfügbar.'
                        : searching
                          ? 'Keine Treffer.'
                          : `Keine ${title} gemeldet.`}
                </p>
            )}
        </section>
    );
}

export default function Inventory({ fleet }: { fleet: Fleet }) {
    const [filter, setFilter] = useState('');
    const [search, setSearch] = useState('');
    const targets = useMemo(() => sorted(fleet.targets), [fleet.targets]);
    const system = targets.find((t) => t.id === filter);
    const selected = useMemo(() => (system ? [system] : targets), [system, targets]);
    const data = useMemo(() => inventory(selected), [selected]);
    const term = search.trim().toLowerCase();
    const packages = data.packages.filter(([pkg]) => pkg.toLowerCase().includes(term));
    const stacks = data.stacks.filter(({ stack }) => matchesStack(stack, term));
    return (
        <main id="content" className="inventory">
            <Head title="Inventar" />
            <div className="page-title between">
                <h1>Inventar</h1>
                <span role="status" className="sr-only">
                    {packages.length} {packages.length === 1 ? 'Paket' : 'Pakete'} · {stacks.length}{' '}
                    {stacks.length === 1 ? 'Stack' : 'Stacks'}
                </span>
                {targets.length > 0 && (
                    <div className="toolbar inventory-filters">
                        <Search label="Paket, Stack, Dienst, Image" value={search} onChange={setSearch} />
                        <select
                            aria-label="Inventar nach System filtern"
                            value={system?.id ?? ''}
                            onChange={(e) => setFilter(e.target.value)}
                        >
                            <option value="">Alle Systeme</option>
                            {targets.map((t) => (
                                <option key={t.id} value={t.id}>
                                    {name(t)} · {t.host}
                                </option>
                            ))}
                        </select>
                    </div>
                )}
                {targets.length > 0 && <SkipLink to="stacks">Zu den Docker-Stacks ↓</SkipLink>}
            </div>
            {!targets.length ? (
                <Empty icon="database" title="Noch keine Systeme">
                    <p>Verbinde ein System, um seine Pakete und Docker-Stacks zu sehen.</p>
                    <Enrollment central={fleet.central} />
                </Empty>
            ) : (
                <div className="catalogs" key={`${system?.id}:${term}`}>
                    <Catalog targets={selected} items={packages} searching={!!term}>
                        {([pkg, systems]) => <PackageRow key={pkg} pkg={pkg} systems={systems} />}
                    </Catalog>
                    <Catalog targets={selected} items={stacks} docker searching={!!term}>
                        {({ target, stack }) => (
                            <StackRow key={stackPath(target, stack.name)} target={target} stack={stack} />
                        )}
                    </Catalog>
                </div>
            )}
        </main>
    );
}
