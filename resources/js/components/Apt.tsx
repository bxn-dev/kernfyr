import { Link, useForm, useHttp } from '@inertiajs/react';
import { useEffect, useState } from 'react';
import { Trans, useTranslation } from 'react-i18next';
import { available, current, name, pending, securityUpdates, time } from '@/fleet';
import type { AptPolicy, Plan, Target } from '@/types/fleet';
import { Actions, Dialog, Empty, ErrorMessage, Search } from './Controls';
import { Icon } from './Icon';
import { Approval, JobButton, Packages, Removals, usePending } from './Operations';

function Suggestions({ id, prefix, pick }: { id: string; prefix: string; pick: (value: string) => void }) {
    const { t } = useTranslation();
    const { post, cancel } = useHttp<{ prefix: string }, { names: string[] }>({ prefix });
    const [names, setNames] = useState<string[]>();
    const [error, setError] = useState(false);
    useEffect(() => {
        let current = true;
        const timer = setTimeout(() => {
            void post(`/api/targets/${id}/packages`).then(
                (response) => {
                    if (current) setNames(response.names);
                },
                () => {
                    if (current) setError(true);
                },
            );
        }, 250);
        return () => {
            current = false;
            clearTimeout(timer);
            cancel();
        };
    }, [cancel, id, post]);
    return (
        <div className="suggestions" aria-live="polite">
            {error ? (
                <p>{t('apt.unavailable')}</p>
            ) : names?.length === 0 ? (
                <p>{t('apt.noMatches')}</p>
            ) : (
                names?.map((pkg) => (
                    <button key={pkg} type="button" className="small" onClick={() => pick(pkg)}>
                        {pkg}
                    </button>
                ))
            )}
        </div>
    );
}

function Preview({ target, close, done }: { target: Target; close: () => void; done: () => void }) {
    const { t } = useTranslation();
    const form = useForm({ action: 'preview', package: '' });
    const job = usePending(target, done);
    const prefix = form.data.package.trim();
    const [picked, setPicked] = useState(false);
    const locked = form.processing || job.waiting;
    return (
        <Dialog title={t('apt.install')} close={close}>
            <form
                autoComplete="off"
                onSubmit={(event) => {
                    event.preventDefault();
                    form.transform((data) => ({ ...data, package: prefix }));
                    form.post(`/systeme/${target.id}/auftraege`, {
                        preserveScroll: true,
                        onSuccess: ({ flash }) => job.track(flash.job),
                    });
                }}
            >
                <p>APT · {name(target)}</p>
                <label>
                    {t('apt.package')}
                    <input
                        type="search"
                        placeholder={t('apt.example')}
                        minLength={2}
                        maxLength={255}
                        required
                        spellCheck={false}
                        autoCapitalize="off"
                        readOnly={locked}
                        value={form.data.package}
                        onChange={(e) => {
                            setPicked(false);
                            form.setData('package', e.target.value);
                        }}
                    />
                </label>
                {available(target) && !locked && !picked && /^[a-z0-9][a-z0-9.+-]+$/.test(prefix) && (
                    <Suggestions
                        key={prefix}
                        id={target.id}
                        prefix={prefix}
                        pick={(value) => {
                            setPicked(true);
                            form.setData('package', value);
                        }}
                    />
                )}
                <ErrorMessage>{form.errors.action || job.error}</ErrorMessage>
                {job.waiting && <p role="status">{job.step}</p>}
                <Actions
                    label={locked ? t('apt.checking') : t('apt.preview')}
                    disabled={locked || !available(target)}
                    cancel={close}
                />
            </form>
        </Dialog>
    );
}

type Review = { plan: Plan; package?: string; policy: AptPolicy };

function ApprovePlan({
    target,
    review,
    close,
    policy,
}: {
    target: Target;
    review: Review;
    close: () => void;
    policy: AptPolicy;
}) {
    const { t } = useTranslation();
    const { plan, package: pkg, policy: allowed } = review;
    const { updates, removals } = plan.packages;
    const { state } = target.report;
    const stale = pkg
        ? state.install?.plan.id !== plan.id
        : state.plan?.id !== plan.id ||
          allowed.autoremove !== policy.autoremove ||
          allowed.autoclean !== policy.autoclean ||
          allowed.allow_removals !== policy.allow_removals;
    return (
        <Approval
            target={target}
            title={pkg ? t('apt.preview') : t('apt.approve')}
            task={pkg ? { action: 'install', plan: plan.id } : { action: 'upgrade', plan: plan.id, apt: allowed }}
            close={close}
            stale={stale}
            label={
                pkg
                    ? t('apt.installNow')
                    : removals?.length
                      ? t('apt.start')
                      : t('apt.installCount', { count: updates.length })
            }
        >
            <p>
                {pkg && (
                    <>
                        <b>{pkg}</b> ·{' '}
                    </>
                )}
                {t('common.checked', { time: time(plan.checked) })}
            </p>
            <div className="review" tabIndex={0} role="region" aria-label={t('apt.planned')}>
                <Removals list={removals} title={t('apt.removals')} />
                <Packages list={updates} />
            </div>
            {!pkg && (allowed.autoremove || allowed.autoclean) && (
                <p>
                    {allowed.autoremove && allowed.autoclean
                        ? t('apt.cleanup')
                        : allowed.autoremove
                          ? t('apt.autoremove')
                          : t('apt.autoclean')}
                </p>
            )}
        </Approval>
    );
}

export function Apt({ target, policy }: { target: Target; policy: AptPolicy }) {
    const { t } = useTranslation();
    const [preview, setPreview] = useState(false);
    const [review, setReview] = useState<Review>();
    const [search, setSearch] = useState('');
    const { plan, install } = target.report.state;
    const action = current(target)?.job.action;
    const updating =
        action?.kind === 'scan' ||
        action?.kind === 'upgrade' ||
        action?.kind === 'install' ||
        (action?.kind === 'maintenance' && action.packages);
    const changes = plan?.packages;
    const blocked = !!changes?.removals?.length && !policy.allow_removals;
    const excluded = changes && (changes.held.length || changes.kept.length);
    const packages =
        changes?.updates.filter((pkg) => pkg.name.toLowerCase().includes(search.trim().toLowerCase())) ?? [];
    function showInstall() {
        setPreview(false);
        if (install) setReview({ ...install, policy });
    }
    return (
        <>
            <div className="between">
                <div>
                    <h2>
                        {t('common.packages')} {changes?.method === 'full_upgrade' && <code>· full-upgrade</code>}
                    </h2>
                    {plan && <small>{t('common.checked', { time: time(plan.checked) })}</small>}
                </div>
                <div className="toolbar flex-wrap">
                    {target.report.inventory && (
                        <button disabled={!available(target)} onClick={() => setPreview(true)}>
                            <Icon icon="plus" />
                            {t('apt.install')}
                        </button>
                    )}
                    <JobButton task={{ action: 'scan' }} icon="scan" target={target}>
                        {t('apt.check')}
                    </JobButton>
                    {plan && pending(target) > 0 && (
                        <button
                            className="primary"
                            disabled={!available(target) || blocked}
                            onClick={() => setReview({ plan, policy })}
                        >
                            <Icon icon="download" />
                            {t('apt.update')}
                        </button>
                    )}
                </div>
            </div>
            {install && (
                <div className="between notice">
                    <span>
                        <code>{install.package}</code> · {t('apt.ready')}
                    </span>
                    <button className="small" disabled={!available(target)} onClick={showInstall}>
                        {t('apt.review')} <Icon icon="next" />
                    </button>
                </div>
            )}
            {blocked && (
                <p className="notice warn">
                    <Trans
                        i18nKey="apt.blocked"
                        components={{ settings: <Link className="text-link" href="/einstellungen" /> }}
                    />
                </p>
            )}
            {updating && !packages.length && !changes?.removals?.length && !search ? (
                <p role="status">{t('apt.refresh')}</p>
            ) : changes ? (
                <>
                    <Removals
                        list={changes.removals}
                        title={changes.method === 'autoremove' ? t('apt.orphans') : t('apt.removals')}
                    />
                    {changes.held.length > 0 && (
                        <p>
                            <b>{t('apt.held')}</b> {changes.held.join(', ')}
                        </p>
                    )}
                    {changes.kept.length > 0 && (
                        <p>
                            <b>{t('apt.kept')}</b> {changes.kept.join(', ')}
                        </p>
                    )}
                    {changes.updates.length > 0 ? (
                        <>
                            <div className="between">
                                <span>
                                    {t('apt.available', { count: changes.updates.length })} ·{' '}
                                    <b className={changes.updates.some((pkg) => pkg.security) ? 'warn' : ''}>
                                        {securityUpdates(changes.updates)}
                                    </b>
                                </span>
                                {(changes.updates.length > 8 || search) && (
                                    <Search label={t('apt.search')} value={search} onChange={setSearch} />
                                )}
                            </div>
                            {packages.length ? <Packages list={packages} /> : <p>{t('apt.noMatches')}</p>}
                        </>
                    ) : (
                        !changes.removals?.length &&
                        (excluded ? (
                            <Empty icon="warning" title={t('apt.excluded')}>
                                <p>{changes.kept.length ? t('apt.keptHelp') : t('apt.heldHelp')}</p>
                            </Empty>
                        ) : (
                            <Empty icon="confirm" title={t('apt.current')} />
                        ))
                    )}
                </>
            ) : (
                <Empty icon="scan" title={t('apt.unchecked')}>
                    <p>{t('apt.checkHelp')}</p>
                </Empty>
            )}
            {preview && <Preview target={target} close={() => setPreview(false)} done={showInstall} />}
            {review && (
                <ApprovePlan target={target} review={review} policy={policy} close={() => setReview(undefined)} />
            )}
        </>
    );
}

export function Services({ target }: { target: Target }) {
    const { t } = useTranslation();
    const [search, setSearch] = useState('');
    const inventory = target.report.inventory;
    if (!inventory) return <p>{t('services.updateAgent')}</p>;
    const { checked, services } = inventory;
    const filtered = services?.filter((s) => s.unit.toLowerCase().includes(search.toLowerCase().trim()));
    return (
        <>
            <div className="between">
                <div>
                    <h2>{t('services.title')}</h2>
                    <small>{t('common.asOf', { time: time(checked) })}</small>
                </div>
                <JobButton task={{ action: 'inventory' }} icon="reload" target={target}>
                    {t('services.scan')}
                </JobButton>
            </div>
            {services && filtered ? (
                <>
                    <div className="between">
                        <strong>
                            {t('services.status', {
                                active: services.filter((s) => s.active).length,
                                total: services.length,
                            })}
                        </strong>
                        <Search label={t('services.search')} value={search} onChange={setSearch} />
                    </div>
                    <div className="units">
                        {filtered.map((s) => (
                            <div className="between" key={s.unit}>
                                <code>{s.unit}</code>
                                {s.active ? (
                                    <span className="good">{t('services.active')}</span>
                                ) : (
                                    <JobButton
                                        variant="small"
                                        task={{ action: 'start_service', unit: s.unit }}
                                        icon="play"
                                        target={target}
                                    >
                                        {t('common.start')}
                                        <span className="sr-only"> · {s.unit}</span>
                                    </JobButton>
                                )}
                            </div>
                        ))}
                        {!filtered.length && <p>{t('services.noMatches')}</p>}
                    </div>
                </>
            ) : (
                <p>{t('services.unavailable')}</p>
            )}
        </>
    );
}
