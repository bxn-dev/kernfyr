import { useForm } from '@inertiajs/react';
import { useContext, useEffect, useState, type ReactNode } from 'react';
import { available, busy, current, jobResult, jobTitle, name, results, time } from '@/fleet';
import type { AptPolicy, ImageChange, Outcome, Package, Removal, Target } from '@/types/fleet';
import { Actions, Dialog, ErrorMessage, WaitingForAgent } from './Controls';
import { Icon, type SymbolName } from './Icon';

type Request =
    | { action: 'scan' | 'compose_scan' | 'inventory' }
    | { action: 'start_service'; unit: string }
    | { action: 'start_stack'; project: string; service?: string }
    | { action: 'upgrade'; plan: string; apt: AptPolicy }
    | { action: 'install' | 'compose_update' | 'compose_major'; plan: string };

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
                    {stale
                        ? 'Die Freigabe ist nicht mehr aktuell. Schließe das Fenster und prüfe den neuen Stand.'
                        : !target.online
                          ? 'Agent nicht verbunden.'
                          : form.errors.action}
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

function address({ host, port }: Target) {
    return `${host.includes(':') ? `[${host}]` : host}:${port}`;
}

// Only the matching, acknowledged job can advance an editor or clear a draft.
export function usePending(target: Target, done: () => void) {
    const setWaiting = useContext(WaitingForAgent);
    const [id, setId] = useState('');
    const [error, setError] = useState('');
    const active = current(target);
    const result = id ? jobResult(target, id) : null;
    // Even when live updates are paused, finish the request made in this dialog.
    useEffect(() => {
        if (!id) return;
        setWaiting(true);
        return () => setWaiting(false);
    }, [id, setWaiting]);
    useEffect(() => {
        if (!id) return;
        if (result) {
            setId('');
            if (result.result === 'success') done();
            else setError(result.detail);
        } else if (!target.online || active?.job.id !== id) {
            setId('');
            setError('Auftrag nicht bestätigt. Prüfe den Verlauf, bevor du es erneut versuchst.');
        }
    }, [active?.job.id, id, result, target.online, done]);
    return {
        waiting: !!id,
        step: active?.step || 'Warte auf Agent …',
        error,
        track: (job: unknown) => {
            setError('');
            if (typeof job === 'string') setId(job);
            else setError('Keine Auftragsnummer erhalten. Prüfe den Verlauf.');
        },
    };
}

export function TargetNotes({ target }: { target: Target }) {
    const { state, reboot_required } = target.report;
    return (
        <>
            {!target.online && (
                <p className="notice warn">
                    Offline · Letzter Kontakt: {time(target.seen)}.{' '}
                    {busy(target)
                        ? 'Auftrag nicht bestätigt. Der Agent meldet den Stand nach der Wiederverbindung.'
                        : 'Angezeigt wird der letzte bekannte Stand.'}
                </p>
            )}
            {target.notice && target.online && <p className="notice warn">{target.notice}</p>}
            {!busy(target) && state.last && state.last.result !== 'success' && (
                <p className="notice err">
                    {state.last.result === 'error' ? 'Letzter Lauf fehlgeschlagen' : 'Ausgang unklar'}:{' '}
                    {state.last.detail}
                </p>
            )}
            {reboot_required && (
                <p className="notice warn">Neustart erforderlich. Starte den Gast bei Gelegenheit manuell neu.</p>
            )}
        </>
    );
}

function Elapsed({ started }: { started: number }) {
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
    const { running, pending_ack, last } = target.report.state;
    const active = current(target);
    const job = active?.job ?? (showLast ? last?.progress.job : null);
    if (!job) return null;
    const phase = running ? 1 : target.queued ? 0 : pending_ack ? 2 : 3;
    const moving = !!active && target.online;
    return (
        <section aria-label="Auftragsstatus" className={`transmission ${moving ? 'moving' : ''}`}>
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
                {['Gesendet', 'Auf dem Gast', 'Ergebnis', 'Bestätigt'].map((step, index) => (
                    <li key={step} data-reached={index <= phase} aria-current={index === phase ? 'step' : undefined}>
                        <i aria-hidden="true" />
                        {step}
                    </li>
                ))}
            </ol>
            <div className="step">
                {moving ? (
                    <LiveStep key={job.id} step={active.step} />
                ) : active ? (
                    <span role="status" className="warn">
                        Verbindung unterbrochen · {active.step}
                    </span>
                ) : (
                    last && (
                        <>
                            <b className={last.result}>{results[last.result]}</b> · {last.detail}
                        </>
                    )
                )}
            </div>
        </section>
    );
}

export function Packages({ list }: { list: Package[] }) {
    return (
        <div className="changes">
            {list.map((pkg) => (
                <div key={`${pkg.name}:${pkg.arch}`}>
                    <b>
                        {pkg.name} <small>{pkg.arch}</small>
                    </b>
                    {pkg.security && (
                        <span className="warn inline-flex items-center gap-1">
                            <Icon icon="shield" size={14} /> Sicherheit
                        </span>
                    )}
                    <div className="versions">
                        <code>{pkg.from ?? 'Neu'}</code>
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
    return (
        <div className="changes">
            {list.map((image) => (
                <div key={`${image.project}/${image.service}:${image.digest}`}>
                    <b>
                        {image.project}/{image.service}
                    </b>
                    <small>{image.source ?? 'Tag bleibt gleich'}</small>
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
    return (
        <>
            <p>{outcome.detail}</p>
            <Removals list={outcome.removals} title="Beim Update entfernt" />
            <Removals list={outcome.orphans} title="Verwaiste Abhängigkeiten entfernt" />
            <Packages list={outcome.changes} />
            {outcome.images && <ImageChanges list={outcome.images} />}
        </>
    );
}

export function Agent({ target }: { target: Target }) {
    const form = useForm({ action: 'remove' });
    const [confirm, setConfirm] = useState(false);
    const blocked = target.online && busy(target);
    return (
        <>
            <dl className="facts">
                <dt>Hostname</dt>
                <dd>{target.report.hostname}</dd>
                <dt>Adresse</dt>
                <dd>{address(target)}</dd>
                <dt>Agent</dt>
                <dd>
                    v{target.report.version} · {target.report.arch}
                </dd>
                <dt>Verbindung</dt>
                <dd>WSS · gegenseitige TLS-Authentifizierung</dd>
                <dt>Fingerabdruck (SHA-256)</dt>
                <dd>
                    <code>{target.pin}</code>
                </dd>
                <dt>Zuletzt gesehen</dt>
                <dd>{time(target.seen)}</dd>
            </dl>
            <button className="danger justify-self-start" disabled={blocked} onClick={() => setConfirm(true)}>
                <Icon icon="trash" />
                System entfernen
            </button>
            {confirm && (
                <Dialog title="System entfernen?" close={() => setConfirm(false)}>
                    <form
                        onSubmit={(e) => {
                            e.preventDefault();
                            form.delete(`/systeme/${target.id}`, { onSuccess: () => setConfirm(false) });
                        }}
                    >
                        <p>
                            <b>{name(target)}</b> · <code>{address(target)}</code>
                        </p>
                        <p>
                            Die Zentrale löscht die Verbindung und den Verlauf dieses Systems. Der Agent bleibt
                            installiert. Bereits gestartete Aufträge laufen weiter.
                        </p>
                        <ErrorMessage>{form.errors.action}</ErrorMessage>
                        <Actions
                            label="System entfernen"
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
