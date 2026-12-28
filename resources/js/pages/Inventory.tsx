import { Head, Link } from '@inertiajs/react';
import { useMemo, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { stackPath } from '@/components/Compose';
import { Dialog, Empty, Search, SkipLink } from '@/components/Controls';
import { Enrollment } from '@/components/Enrollment';
import { Icon } from '@/components/Icon';
import { containers, matchesStack, name, projects, sorted, time } from '@/fleet';
import type { Fleet, Stack, Target } from '@/types/fleet';

function inventory(targets: Target[], language: string) {
    const collator = new Intl.Collator(language);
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
        packages: [...packages].sort(([a], [b]) => collator.compare(a, b)),
        stacks: stacks.sort((a, b) => collator.compare(a.stack.name, b.stack.name)),
    };
}

function checked({ report }: Target, docker: boolean) {
    if (docker) return report.state.compose?.checked;
    if (report.inventory?.packages) return report.inventory.checked;
}

function Systems({ targets, docker = false }: { targets: Target[]; docker?: boolean }) {
    const { t } = useTranslation();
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
                                {target.online ? t('common.online') : t('common.offline')}
                            </small>
                            {date !== undefined ? (
                                <small className="block">{t('common.asOf', { time: time(date) })}</small>
                            ) : (
                                <small className="block warn">
                                    {docker ? t('inventory.noStackList') : t('inventory.noPackageList')}
                                </small>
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
    const { t } = useTranslation();
    const [expanded, setExpanded] = useState(false);
    return (
        <>
            <button className="inventory-row" aria-expanded={expanded} onClick={() => setExpanded(!expanded)}>
                <strong>{pkg}</strong>
                <small className="truncate">
                    {systems.length > 3
                        ? t('common.systems', { count: systems.length })
                        : systems.map(name).join(' · ')}
                </small>
                <Icon icon="next" />
            </button>
            {expanded && <Systems targets={systems} />}
        </>
    );
}

function StackRow({ target, stack }: { target: Target; stack: Stack }) {
    const { t } = useTranslation();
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
                    {target.online ? t('overview.active', { active: running, total: count }) : t('common.offline')}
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
    const { t } = useTranslation();
    const [limit, setLimit] = useState(100);
    const [showSystems, setShowSystems] = useState(false);
    const available = targets.filter((t) => checked(t, docker) !== undefined).length;
    const title = docker ? t('inventory.docker') : t('common.packages');
    return (
        <section id={docker ? 'stacks' : 'pakete'} aria-label={title} scroll-region="">
            <div className="between inventory-heading">
                <h2 className="toolbar">
                    <Icon icon={docker ? 'layers' : 'box'} size={21} />
                    {title} <small>{items.length}</small>
                </h2>
                <button
                    className={`plain small ${available < targets.length ? 'warn' : ''}`}
                    title={t('inventory.details')}
                    aria-haspopup="dialog"
                    onClick={() => setShowSystems(true)}
                >
                    {t('inventory.available', { available, count: targets.length })}
                    <span className="sr-only">{docker ? t('inventory.stackList') : t('inventory.packageList')}</span>
                    <Icon icon="next" size={15} />
                </button>
            </div>
            {showSystems && (
                <Dialog title={t('inventory.status', { title })} close={() => setShowSystems(false)}>
                    <Systems targets={targets} docker={docker} />
                </Dialog>
            )}
            {items.slice(0, limit).map(children)}
            {items.length > limit && (
                <button className="plain more" onClick={() => setLimit(limit + 100)}>
                    {t('inventory.more', { limit, total: items.length })}
                </button>
            )}
            {!items.length && (
                <p>
                    {!available
                        ? t('inventory.noData')
                        : searching
                          ? t('common.noMatches')
                          : docker
                            ? t('inventory.noStacks')
                            : t('inventory.noPackages')}
                </p>
            )}
        </section>
    );
}

export default function Inventory({ fleet }: { fleet: Fleet }) {
    const { t, i18n } = useTranslation();
    const [filter, setFilter] = useState('');
    const [search, setSearch] = useState('');
    const targets = useMemo(() => sorted(fleet.targets), [fleet.targets]);
    const system = targets.find((t) => t.id === filter);
    const selected = useMemo(() => (system ? [system] : targets), [system, targets]);
    const data = useMemo(() => inventory(selected, i18n.language), [selected, i18n.language]);
    const term = search.trim().toLowerCase();
    const packages = data.packages.filter(([pkg]) => pkg.toLowerCase().includes(term));
    const stacks = data.stacks.filter(({ stack }) => matchesStack(stack, term));
    return (
        <main id="content" className="inventory">
            <Head title={t('nav.Inventory')} />
            <div className="page-title between">
                <h1>{t('nav.Inventory')}</h1>
                <span role="status" className="sr-only">
                    {t('common.packageCount', { count: packages.length })} ·{' '}
                    {t('common.stackCount', { count: stacks.length })}
                </span>
                {targets.length > 0 && (
                    <div className="toolbar inventory-filters">
                        <Search label={t('inventory.search')} value={search} onChange={setSearch} />
                        <select
                            aria-label={t('inventory.filter')}
                            value={system?.id ?? ''}
                            onChange={(e) => setFilter(e.target.value)}
                        >
                            <option value="">{t('common.allSystems')}</option>
                            {targets.map((t) => (
                                <option key={t.id} value={t.id}>
                                    {name(t)} · {t.host}
                                </option>
                            ))}
                        </select>
                    </div>
                )}
                {targets.length > 0 && <SkipLink to="stacks">{t('inventory.skip')}</SkipLink>}
            </div>
            {!targets.length ? (
                <Empty icon="database" title={t('common.noSystems')}>
                    <p>{t('inventory.hint')}</p>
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
