import { Head, Link } from '@inertiajs/react';
import { useMemo, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { stackPath } from '@/components/Compose';
import { Dialog, Empty, Search, SkipLink } from '@/components/Controls';
import { Enrollment } from '@/components/Enrollment';
import { Icon } from '@/components/Icon';
import { containers, matches, matchesStack, name, projects, sorted, systems, time } from '@/fleet';
import type { Appliance, Component, Fleet, Stack, System, Target } from '@/types/fleet';

function inventory(selected: System[], language: string) {
    const collator = new Intl.Collator(language);
    const packages = new Map<string, Target[]>();
    const targets: Target[] = [];
    const appliances: Appliance[] = [];
    for (const target of selected) {
        if (!('online' in target)) {
            appliances.push(target);
            continue;
        }
        targets.push(target);
        for (const pkg of target.report.inventory?.packages ?? []) {
            const systems = packages.get(pkg);
            if (systems) systems.push(target);
            else packages.set(pkg, [target]);
        }
    }
    const stacks = targets.flatMap((target) => projects(target).map((stack) => ({ target, stack })));
    return {
        targets,
        appliances,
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

function ComponentRow({ device, item }: { device: Appliance; item: Component }) {
    const { t } = useTranslation();
    return (
        <Link className="inventory-row" href={`/systeme/${device.id}/updates`}>
            <span>
                <strong>{item.name}</strong>
                <small className="block">
                    {item.installed}
                    {item.latest && item.latest !== item.installed && ` → ${item.latest}`}
                </small>
                <small className="block">{t(`deviceStatus.${item.status}`)}</small>
            </span>
            <span className="text-right">
                {name(device)}
                <small className="block">{t('common.asOf', { time: time(device.seen) })}</small>
            </span>
            <Icon icon="arrow" />
        </Link>
    );
}

function Rows<T>({ items, children }: { items: T[]; children: (item: T) => ReactNode }) {
    const { t } = useTranslation();
    const [limit, setLimit] = useState(100);
    return (
        <>
            {items.slice(0, limit).map(children)}
            {items.length > limit && (
                <button className="plain more" onClick={() => setLimit(limit + 100)}>
                    {t('inventory.more', { limit, total: items.length })}
                </button>
            )}
        </>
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
            <Rows items={items}>{children}</Rows>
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
    const all = useMemo(() => sorted(systems(fleet)), [fleet]);
    const system = all.find((t) => t.id === filter);
    const data = useMemo(() => inventory(system ? [system] : all, i18n.language), [system, all, i18n.language]);
    const { targets, appliances } = data;
    const term = search.trim().toLowerCase();
    const packages = data.packages.filter(([pkg]) => pkg.toLowerCase().includes(term));
    const stacks = data.stacks.filter(({ stack }) => matchesStack(stack, term));
    const components = appliances.flatMap((device) => {
        const items = device.report.inventory.components;
        const visible = matches(device, term)
            ? items
            : items.filter((item) =>
                  [item.name, item.id, item.installed, item.latest].some((value) =>
                      value?.toLowerCase().includes(term),
                  ),
              );
        return visible.map((item) => ({ device, item }));
    });
    return (
        <main id="content" className="inventory">
            <Head title={t('nav.Inventory')} />
            <div className="page-title between">
                <h1>{t('nav.Inventory')}</h1>
                <span role="status" className="sr-only">
                    {targets.length > 0 &&
                        `${t('common.packageCount', { count: packages.length })} · ${t('common.stackCount', { count: stacks.length })} `}
                    {appliances.length > 0 && t('inventory.componentCount', { count: components.length })}
                </span>
                {all.length > 0 && (
                    <div className="toolbar inventory-filters">
                        <Search
                            label={
                                appliances.length
                                    ? targets.length
                                        ? t('inventory.searchAll')
                                        : t('inventory.searchDevices')
                                    : t('inventory.search')
                            }
                            value={search}
                            onChange={setSearch}
                        />
                        <select
                            aria-label={t('inventory.filter')}
                            value={system?.id ?? ''}
                            onChange={(e) => setFilter(e.target.value)}
                        >
                            <option value="">{t('common.allSystems')}</option>
                            {all.map((t) => (
                                <option key={t.id} value={t.id}>
                                    {name(t)} · {t.host}
                                </option>
                            ))}
                        </select>
                    </div>
                )}
                {targets.length > 0 && <SkipLink to="stacks">{t('inventory.skip')}</SkipLink>}
                {targets.length > 0 && appliances.length > 0 && (
                    <SkipLink to="komponenten">{t('inventory.skipDevices')}</SkipLink>
                )}
            </div>
            {!all.length ? (
                <Empty icon="database" title={t('common.noSystems')}>
                    <p>{t('inventory.hint')}</p>
                    <Enrollment central={fleet.central} />
                </Empty>
            ) : (
                <div className="catalogs" key={`${system?.id}:${term}`}>
                    {targets.length > 0 && (
                        <>
                            <Catalog targets={targets} items={packages} searching={!!term}>
                                {([pkg, systems]) => <PackageRow key={pkg} pkg={pkg} systems={systems} />}
                            </Catalog>
                            <Catalog targets={targets} items={stacks} docker searching={!!term}>
                                {({ target, stack }) => (
                                    <StackRow key={stackPath(target, stack.name)} target={target} stack={stack} />
                                )}
                            </Catalog>
                        </>
                    )}
                    {appliances.length > 0 && (
                        <section id="komponenten" aria-label={t('inventory.components')} scroll-region="">
                            <div className="between inventory-heading">
                                <h2 className="toolbar">
                                    <Icon icon="monitor" size={21} />
                                    {t('inventory.components')} <small>{components.length}</small>
                                </h2>
                            </div>
                            <Rows items={components}>
                                {({ device, item }) => (
                                    <ComponentRow key={`${device.id}:${item.id}`} device={device} item={item} />
                                )}
                            </Rows>
                            {!components.length && <p>{term ? t('common.noMatches') : t('inventory.noData')}</p>}
                        </section>
                    )}
                </div>
            )}
        </main>
    );
}
