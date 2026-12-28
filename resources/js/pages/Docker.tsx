import { Head, Link } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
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
    const { t } = useTranslation();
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
            <Head title={project ? `${project} · ${t('nav.Docker')}` : t('nav.Docker')} />
            <div className="page-title between">
                <div className="page-meta">
                    <h1>{t('nav.Docker')}</h1>
                    <span>{t('map.machines', { count: fleet.targets.length })}</span>
                    <span>{t('common.stackCount', { count: stackCount })}</span>
                    <span className={updates ? 'warn' : ''}>{t('common.updates', { count: updates })}</span>
                </div>
                {fleet.targets.length > 0 && <Search label={t('map.search')} value={search} onChange={setSearch} />}
            </div>
            <div className={`map-layout ${system ? 'with-inspector' : ''}`}>
                {machines.length ? (
                    <DockerMap machines={machines} system={system} project={project} />
                ) : search ? (
                    <Empty icon="search" title={t('map.noMatches')}>
                        <button onClick={() => setSearch('')}>{t('map.clear')}</button>
                    </Empty>
                ) : (
                    <Empty icon="layers" title={t('map.empty')}>
                        <p>{t('map.connect')}</p>
                        <Enrollment central={fleet.central} />
                    </Empty>
                )}
                {system && (
                    <aside
                        className="inspector"
                        key={system}
                        ref={inspector}
                        tabIndex={-1}
                        aria-label={t('map.details')}
                    >
                        <div className="between">
                            <div>
                                <span className="eyebrow">
                                    {target?.online
                                        ? t('common.online')
                                        : target
                                          ? t('common.offline')
                                          : t('runs.removed')}
                                </span>
                                <h2>{target ? name(target) : t('map.missing')}</h2>
                            </div>
                            <Link
                                href="/docker"
                                preserveScroll
                                preserveState
                                className="button plain square"
                                aria-label={t('map.close')}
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
