import { useForm } from '@inertiajs/react';
import { useEffect, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { available, busy, current, jobResult, jobTitle, name, time } from '@/fleet';
import { translateMessage } from '@/messages';
import type { AptPolicy, ImageChange, Outcome, Package, Removal, System, Target } from '@/types/fleet';
import { Actions, Dialog, ErrorMessage } from './Controls';
import { Icon, type SymbolName } from './Icon';

type Request =
    | { action: 'scan' | 'compose_scan' | 'inventory' }
    | { action: 'start_service'; unit: string }
    | { action: 'start_stack'; project: string; service?: string }
    | { action: 'upgrade'; plan: string; apt: AptPolicy }
    | { action: 'agent_update' | 'install' | 'compose_update' | 'compose_major'; plan: string };

export function JobButton({
    target,
    task,
    children,
    icon,
    variant = '',
}: {
    target: Target;
    task: Request;
    children: ReactNode;
    icon: SymbolName;
    variant?: string;
}) {
    const form = useForm(task);
    return (
        <form
            className="inline-job"
            onSubmit={(event) => {
                event.preventDefault();
                form.post(`/systeme/${target.id}/auftraege`, { preserveScroll: true });
            }}
        >
            <button type="submit" className={variant} disabled={!available(target) || form.processing}>
                <Icon icon={icon} />
                {children}
            </button>
            <ErrorMessage>{form.errors.action}</ErrorMessage>
        </form>
    );
}

export function Approval({
    target,
    task,
    title,
    close,
    label,
    children,
    stale,
    major = false,
}: {
    target: Target;
    task: Extract<Request, { plan: string }>;
    title: string;
    close: () => void;
    label: string;
    children: ReactNode;
    stale: boolean;
    major?: boolean;
}) {
    const { t } = useTranslation();
    const form = useForm(task);
    return (
        <Dialog title={title} close={close}>
            <form
                onSubmit={(event) => {
                    event.preventDefault();
                    form.post(`/systeme/${target.id}/auftraege`, { preserveScroll: true, onSuccess: close });
                }}
            >
                <p>
                    <b>{name(target)}</b> · <code>{address(target)}</code>
                </p>
                {children}
                <ErrorMessage>
                    {stale ? t('tasks.stale') : !target.online ? t('messages.disconnected') : form.errors.action}
                </ErrorMessage>
                <Actions
                    cancel={close}
                    label={label}
                    danger={major}
                    disabled={stale || form.processing || !available(target)}
                />
            </form>
        </Dialog>
    );
}

export function address({ host, port }: System) {
    return `${host.includes(':') ? `[${host}]` : host}:${port}`;
}

// Only the matching, acknowledged job can advance an editor or clear a draft.
export function usePending(target: Target, done: () => void) {
    const { t } = useTranslation();
    const [id, setId] = useState('');
    const [error, setError] = useState('');
    const active = current(target);
    const result = id ? jobResult(target, id) : null;
    useEffect(() => {
        if (!id) return;
        if (result) {
            setId('');
            if (result.result === 'success') done();
            else setError(result.detail);
        } else if (!target.online || active?.job.id !== id) {
            setId('');
            setError(t('tasks.notConfirmed'));
        }
    }, [active?.job.id, id, result, target.online, done, t]);
    return {
        waiting: !!id,
        step: active?.step || t('tasks.waiting'),
        error,
        track: (job: unknown) => {
            setError('');
            if (typeof job === 'string') setId(job);
            else setError(t('tasks.noId'));
        },
    };
}

export function TargetNotes({ target }: { target: Target }) {
    const { t } = useTranslation();
    const { state, reboot_required } = target.report;
    return (
        <>
            {!target.online && (
                <p className="notice warn">
                    {t('tasks.lastSeen', { time: time(target.seen) })}{' '}
                    {busy(target) ? t('tasks.reconnect') : t('tasks.cached')}
                </p>
            )}
            {target.notice && target.online && <p className="notice warn">{translateMessage(t, target.notice)}</p>}
            {!busy(target) && state.last && state.last.result !== 'success' && (
                <p className="notice err">
                    {t(`tasks.${state.last.result}`, { detail: translateMessage(t, state.last.detail) })}
                </p>
            )}
            {reboot_required && <p className="notice warn">{t('tasks.reboot')}</p>}
        </>
    );
}

export function Elapsed({ started }: { started: number }) {
    const [now, setNow] = useState(() => Date.now());
    useEffect(() => {
        const timer = setInterval(() => setNow(Date.now()), 1000);
        return () => clearInterval(timer);
    }, []);
    const seconds = Math.max(0, Math.floor(now / 1000) - started);
    return (
        <span className="mono">
            {Math.floor(seconds / 60)}:{String(seconds % 60).padStart(2, '0')}
        </span>
    );
}

function LiveStep({ step }: { step: string }) {
    // Show only steps this client actually observed; the agent does not report a percentage.
    const [trace, setTrace] = useState([step]);
    if (trace.at(-1) !== step) setTrace([...trace.slice(-2), step]);
    return (
        <div className="trace">
            {trace.slice(0, -1).map((text, index) => (
                <span key={index} aria-hidden="true">
                    {text} <Icon icon="next" size={14} />
                </span>
            ))}
            <span role="status">{step}</span>
        </div>
    );
}

export function Transmission({ target, showLast = false }: { target: Target; showLast?: boolean }) {
    const { t } = useTranslation();
    const { running, pending_ack, last } = target.report.state;
    const active = current(target);
    const job = active?.job ?? (showLast ? last?.progress.job : null);
    if (!job) return null;
    const phase = running ? 1 : target.queued ? 0 : pending_ack ? 2 : 3;
    const moving = !!active && target.online;
    return (
        <section aria-label={t('tasks.status')} className={`transmission ${moving ? 'moving' : ''}`}>
            <div className="between">
                <div className="toolbar">
                    <Icon icon="pulse" size={19} />
                    <strong>{jobTitle(job)}</strong>
                </div>
                {moving && active.started ? (
                    <Elapsed started={active.started} />
                ) : (
                    !active && last && <span className="mono">{time(last.finished)}</span>
                )}
            </div>
            <ol className="phases">
                {(['sent', 'guest', 'result', 'confirmed'] as const).map((step, index) => (
                    <li key={step} data-reached={index <= phase} aria-current={index === phase ? 'step' : undefined}>
                        <i aria-hidden="true" />
                        {t(`tasks.${step}`)}
                    </li>
                ))}
            </ol>
            <div className="step">
                {moving ? (
                    <LiveStep key={job.id} step={active.step} />
                ) : active ? (
                    <span role="status" className="warn">
                        {active.job.action.kind === 'agent_update'
                            ? t('agent.reconnecting')
                            : t('tasks.disconnected', { step: active.step })}
                    </span>
                ) : (
                    last && (
                        <>
                            <b className={last.result}>{t(`common.${last.result}`)}</b> ·{' '}
                            {translateMessage(t, last.detail)}
                        </>
                    )
                )}
            </div>
        </section>
    );
}

export function Packages({ list }: { list: Package[] }) {
    const { t } = useTranslation();
    return (
        <div className="changes">
            {list.map((pkg) => (
                <div key={`${pkg.name}:${pkg.arch}`}>
                    <b>
                        {pkg.name} <small>{pkg.arch}</small>
                    </b>
                    {pkg.security && (
                        <span className="warn inline-flex items-center gap-1">
                            <Icon icon="shield" size={14} /> {t('tasks.security')}
                        </span>
                    )}
                    <div className="versions">
                        <code>{pkg.from ?? t('tasks.new')}</code>
                        <Icon icon="arrow" size={14} />
                        <code>{pkg.to}</code>
                    </div>
                </div>
            ))}
        </div>
    );
}

export function Removals({ list, title }: { list?: Removal[]; title: string }) {
    return list?.length ? (
        <div className="removals">
            <strong>{title}</strong>
            {list.map((pkg) => (
                <div key={`${pkg.name}:${pkg.arch}`} className="between">
                    <b>
                        {pkg.name} <small>{pkg.arch}</small>
                    </b>
                    <code>{pkg.version}</code>
                </div>
            ))}
        </div>
    ) : null;
}

export function short(digest: string) {
    return digest.replace(/^sha256:/, '').slice(0, 12);
}

export function ImageChanges({ list }: { list: ImageChange[] }) {
    const { t } = useTranslation();
    return (
        <div className="changes">
            {list.map((image) => (
                <div key={`${image.project}/${image.service}:${image.digest}`}>
                    <b>
                        {image.project}/{image.service}
                    </b>
                    <small>{image.source ?? t('tasks.sameTag')}</small>
                    <div className="versions">
                        <code title={image.previous}>
                            {image.from} · {short(image.previous)}
                        </code>
                        <Icon icon="arrow" size={14} />
                        <code title={image.digest}>
                            {image.to} · {short(image.digest)}
                        </code>
                    </div>
                </div>
            ))}
        </div>
    );
}

export function Changes({ outcome }: { outcome: Outcome }) {
    const { t } = useTranslation();
    return (
        <>
            <p>{translateMessage(t, outcome.detail)}</p>
            <Removals list={outcome.removals} title={t('tasks.removed')} />
            <Removals list={outcome.orphans} title={t('tasks.orphans')} />
            <Packages list={outcome.changes} />
            {outcome.images && <ImageChanges list={outcome.images} />}
        </>
    );
}

export function Agent({ target }: { target: Target }) {
    const { t } = useTranslation();
    const [review, setReview] = useState<Target['agent_update']>(null);
    const update = target.agent_update;
    return (
        <>
            <dl className="facts">
                <dt>{t('agent.hostname')}</dt>
                <dd>{target.report.hostname}</dd>
                <dt>{t('agent.address')}</dt>
                <dd>{address(target)}</dd>
                <dt>{t('common.agent')}</dt>
                <dd className="toolbar flex-wrap">
                    <span>
                        v{target.report.version} · {target.report.arch}
                    </span>
                    {update &&
                        (target.report.self_update ? (
                            <button
                                className="primary small"
                                disabled={!available(target)}
                                onClick={() => setReview(update)}
                            >
                                <Icon icon="download" size={15} />
                                {t('agent.update', { version: update.version })}
                            </button>
                        ) : (
                            <span>{t('agent.reinstall', { version: update.version })}</span>
                        ))}
                </dd>
                <dt>{t('agent.connection')}</dt>
                <dd>{t('agent.tls')}</dd>
                <dt>{t('agent.fingerprint')}</dt>
                <dd>
                    <code>{target.pin}</code>
                </dd>
                <dt>{t('agent.lastSeen')}</dt>
                <dd>{time(target.seen)}</dd>
            </dl>
            {review && (
                <Approval
                    target={target}
                    title={t('agent.update', { version: review.version })}
                    task={{ action: 'agent_update', plan: review.sha256 }}
                    label={t('apt.start')}
                    close={() => setReview(null)}
                    stale={!target.report.self_update || update?.sha256 !== review.sha256}
                >
                    <p>
                        v{target.report.version} → v{review.version} · {review.arch}
                    </p>
                    <p>{t('agent.restart')}</p>
                </Approval>
            )}
            <RemoveSystem target={target} />
        </>
    );
}

export function RemoveSystem({ target }: { target: System }) {
    const { t } = useTranslation();
    const form = useForm({ action: 'remove' });
    const [confirm, setConfirm] = useState(false);
    const blocked = 'online' in target ? target.online && busy(target) : !!target.report.running;
    return (
        <>
            <button className="danger justify-self-start" disabled={blocked} onClick={() => setConfirm(true)}>
                <Icon icon="trash" />
                {t('agent.remove')}
            </button>
            {confirm && (
                <Dialog title={t('agent.confirm')} close={() => setConfirm(false)}>
                    <form
                        onSubmit={(e) => {
                            e.preventDefault();
                            form.delete(`/systeme/${target.id}`, { onSuccess: () => setConfirm(false) });
                        }}
                    >
                        <p>
                            <b>{name(target)}</b> · <code>{address(target)}</code>
                        </p>
                        <p>{'online' in target ? t('agent.consequence') : t('device.remove')}</p>
                        <ErrorMessage>{form.errors.action}</ErrorMessage>
                        <Actions
                            label={t('agent.remove')}
                            danger
                            cancel={() => setConfirm(false)}
                            disabled={blocked || form.processing}
                        />
                    </form>
                </Dialog>
            )}
        </>
    );
}
