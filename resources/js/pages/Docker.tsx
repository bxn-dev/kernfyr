import { Head, Link } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';
import { Compose } from '@/components/Compose';
import { Empty, Search } from '@/components/Controls';
import { DockerMap, useDockerMap } from '@/components/DockerMap';
import { Enrollment } from '@/components/Enrollment';
import { Icon } from '@/components/Icon';
import { TargetNotes, Transmission } from '@/components/Operations';
import { name, projects, proposals } from '@/fleet';
import type { Fleet } from '@/types/fleet';

type Props = { fleet: Fleet; system: string | null; project: string | null };

export default function Docker({ fleet, system, project }: Props) {
    const [search, setSearch] = useState('');
    const inspector = useRef<HTMLElement>(null);
    const target = fleet.targets.find((t) => t.id === system);
    const { machines, stackCount } = useDockerMap(fleet.targets, search);
    const updates = proposals(fleet.targets.flatMap(projects));
    useEffect(() => {
        const panel = inspector.current;
        if (!panel) return;
        panel.scrollTop = 0;
        if (matchMedia('(max-width: 51rem)').matches) {
            panel.focus({ preventScroll: true });
            panel.scrollIntoView({ block: 'start' });
        }
    }, [system, project]);
    return (
        <main id="content" className="docker-page">
            <Head title={project ? `${project} · Docker` : 'Docker'} />
            <div className="page-title between">
                <div className="page-meta">
                    <h1>Docker</h1>
                    <span>
                        {fleet.targets.length} {fleet.targets.length === 1 ? 'Maschine' : 'Maschinen'}
                    </span>
                    <span>
                        {stackCount} {stackCount === 1 ? 'Stack' : 'Stacks'}
                    </span>
                    <span className={updates ? 'warn' : ''}>
                        {updates} {updates === 1 ? 'Update' : 'Updates'}
                    </span>
                </div>
                {fleet.targets.length > 0 && (
                    <Search label="Maschine, Stack oder Image" value={search} onChange={setSearch} />
                )}
            </div>
            <div className={`map-layout ${system ? 'with-inspector' : ''}`}>
                {machines.length ? (
                    <DockerMap machines={machines} system={system} project={project} />
                ) : search ? (
                    <Empty icon="search" title="Keine Treffer">
                        <button onClick={() => setSearch('')}>Suche löschen</button>
                    </Empty>
                ) : (
                    <Empty icon="layers" title="Noch keine Maschinen">
                        <p>Verbinde einen Gast. Die Docker-Prüfung liest seine Compose-Stacks ein.</p>
                        <Enrollment central={fleet.central} />
                    </Empty>
                )}
                {system && (
                    <aside className="inspector" key={system} ref={inspector} tabIndex={-1} aria-label="Docker-Details">
                        <div className="between">
                            <div>
                                <span className="eyebrow">
                                    {target?.online ? 'Online' : target ? 'Offline' : 'Entfernt'}
                                </span>
                                <h2>{target ? name(target) : 'Maschine nicht gefunden'}</h2>
                            </div>
                            <Link
                                href="/docker"
                                preserveScroll
                                preserveState
                                className="button plain square"
                                aria-label="Details schließen"
                            >
                                <Icon icon="cross" size={21} />
                            </Link>
                        </div>
                        {target && (
                            <>
                                <Link href={`/systeme/${system}/docker`} className="toolbar text-link">
                                    {target.host}
                                    <Icon icon="arrow" />
                                </Link>
                                <Transmission target={target} />
                                <TargetNotes target={target} />
                                <Compose target={target} canvas project={project} />
                            </>
                        )}
                    </aside>
                )}
            </div>
        </main>
    );
}
