import { Link, useForm } from '@inertiajs/react';
import { useState } from 'react';
import { available, busy, containers, name, projects, proposals, time } from '@/fleet';
import type { Proposal, Stack, Target } from '@/types/fleet';
import { Actions, Dialog, Empty, ErrorMessage } from './Controls';
import { Icon } from './Icon';
import { Approval, ImageChanges, JobButton, short, usePending } from './Operations';

function Deploy({ target, close }: { target: Target; close: () => void }) {
    // No remember key: credentials in .env must never be written to browser history.
    const form = useForm({ project: '', compose: '', env: '' });
    const job = usePending(target, close);
    const locked = form.processing || job.waiting;
    return (
        <Dialog title="Neuer Stack" close={close}>
            <form
                autoComplete="off"
                onSubmit={(event) => {
                    event.preventDefault();
                    form.post(`/systeme/${target.id}/stacks`, {
                        preserveScroll: true,
                        onSuccess: ({ flash }) => job.track(flash.job),
                    });
                }}
            >
                <p>
                    Docker Compose · <b>{name(target)}</b> · <code>{target.host}</code>
                </p>
                <label>
                    Stack-Name
                    <input
                        spellCheck={false}
                        required
                        pattern="[a-z0-9][a-z0-9_\-]*"
                        maxLength={63}
                        placeholder="intranet"
                        autoCapitalize="off"
                        readOnly={locked}
                        value={form.data.project}
                        onChange={(e) => form.setData('project', e.target.value)}
                        title="Beginne mit einem Kleinbuchstaben oder einer Zahl. Auch Bindestrich und Unterstrich sind erlaubt."
                    />
                </label>
                <label>
                    compose.yaml
                    <textarea
                        rows={9}
                        required
                        spellCheck={false}
                        readOnly={locked}
                        placeholder={'services:\n  web:\n    image: nginx:stable-alpine'}
                        value={form.data.compose}
                        onChange={(e) => form.setData('compose', e.target.value)}
                    />
                </label>
                <label>
                    .env <span>(optional)</span>
                    <textarea
                        rows={3}
                        spellCheck={false}
                        readOnly={locked}
                        placeholder="VERSION=1.0.0"
                        value={form.data.env}
                        onChange={(e) => form.setData('env', e.target.value)}
                    />
                </label>
                <ErrorMessage>{form.errors.project || job.error}</ErrorMessage>
                {job.waiting && <p role="status">{job.step}</p>}
                <Actions
                    label={locked ? 'Starte …' : 'Stack starten'}
                    disabled={locked || !available(target)}
                    cancel={close}
                />
            </form>
        </Dialog>
    );
}

function serviceCount(count: number) {
    return `${count} ${count === 1 ? 'Dienst' : 'Dienste'}`;
}

export function stackPath(target: Target, project: string) {
    return `/docker/${target.id}/${encodeURIComponent(project)}`;
}

function Project({
    target,
    stack,
    onReview,
}: {
    target: Target;
    stack: Stack;
    onReview: (proposal: Proposal) => void;
}) {
    const regular = stack.updates.find((p) => !p.major);
    const { running, count } = containers(stack);
    const start = (service?: string) => (
        <JobButton
            variant="small"
            target={target}
            task={{ action: 'start_stack', project: stack.name, service }}
            icon="play"
        >
            {service ? 'Starten' : 'Stack starten'}
            <span className="sr-only">
                {' '}
                · {stack.name}
                {service && `/${service}`}
            </span>
        </JobButton>
    );
    return (
        <article className="project">
            <div className="between">
                <div>
                    <h3 className="toolbar">
                        <Icon icon="layers" />
                        {stack.name}
                    </h3>
                    <small>
                        {serviceCount(stack.services.length)} · {running}/{count} Container aktiv
                    </small>
                </div>
                <div className="toolbar flex-wrap">
                    {target.report.inventory && running < count && start()}
                    {regular && (
                        <button
                            className="small primary"
                            disabled={!available(target)}
                            onClick={() => onReview(regular)}
                        >
                            <Icon icon="download" />
                            {serviceCount(regular.changes.length)} aktualisieren
                            <span className="sr-only"> · {stack.name}</span>
                        </button>
                    )}
                </div>
            </div>
            {stack.services.map((service) => {
                const change = regular?.changes.find((c) => c.service === service.name);
                const stopped = service.running < service.replicas;
                return (
                    <div className="service" key={service.name}>
                        <div className="between">
                            <div className="toolbar">
                                <b>{service.name}</b>
                                <span className={`mono ${stopped ? 'warn' : 'good'}`}>
                                    {service.running}/{service.replicas}
                                    <span className="sr-only"> Container aktiv</span>
                                </span>
                            </div>
                            {target.report.inventory && stopped && start(service.name)}
                        </div>
                        <div className="versions">
                            <code title={service.digest}>
                                {service.image} {service.digest && `· ${short(service.digest)}`}
                            </code>
                            {change && (
                                <>
                                    <Icon icon="arrow" size={14} />
                                    <code title={change.digest}>
                                        {change.to} · {short(change.digest)}
                                    </code>
                                </>
                            )}
                        </div>
                        {service.note && <p className="warn">{service.note}</p>}
                        {service.skipped && !service.note && <small>Ohne Versionsprüfung</small>}
                    </div>
                );
            })}
            {stack.updates
                .filter((proposal) => proposal.major)
                .map((proposal) => (
                    <div key={proposal.id} className="between major">
                        <span className="toolbar warn">
                            <Icon icon="warning" />
                            {proposal.changes.map((c) => c.service).join(', ')}
                        </span>
                        <button className="small" disabled={!available(target)} onClick={() => onReview(proposal)}>
                            Major {proposal.changes[0].to.split(':').at(-1)} prüfen
                            <span className="sr-only"> · {stack.name}</span>
                        </button>
                    </div>
                ))}
        </article>
    );
}

function priority(stack: Stack) {
    if (stack.updates.some((p) => !p.major)) return 0;
    return stack.updates.length ? 1 : 2;
}

export function Compose({
    target,
    canvas = false,
    project,
}: {
    target: Target;
    canvas?: boolean;
    project?: string | null;
}) {
    const [deploy, setDeploy] = useState(false);
    const [review, setReview] = useState<{ proposal: Proposal; checked: number }>();
    const plan = target.report.state.compose;
    const stacks = [...projects(target)].sort((a, b) => priority(a) - priority(b));
    const selected = project ? stacks.filter((s) => s.name === project) : stacks;
    const services = stacks.flatMap((s) => s.services);
    const skipped = services.filter((s) => s.skipped).length;
    const notes = services.filter((s) => s.note).length;
    const major = review?.proposal.major;
    if (!target.report.compose_supported) {
        return (
            <p className="notice">
                Dieser Agent unterstützt Docker noch nicht. Installiere ihn über „System hinzufügen“ erneut. Die
                Kopplung bleibt erhalten.
            </p>
        );
    }
    return (
        <>
            <div className="between">
                {!canvas && (
                    <Link className="toolbar text-link" href={`/docker/${target.id}`}>
                        <Icon icon="layers" />
                        Zur Docker-Karte
                    </Link>
                )}
                <div className="toolbar flex-wrap">
                    <JobButton task={{ action: 'compose_scan' }} target={target} icon="scan">
                        Docker prüfen
                    </JobButton>
                    {target.report.inventory && (
                        <button disabled={!available(target)} onClick={() => setDeploy(true)}>
                            <Icon icon="plus" />
                            Neuer Stack
                        </button>
                    )}
                </div>
            </div>
            {plan ? (
                <>
                    <div>
                        <strong>
                            {stacks.length} {stacks.length === 1 ? 'Stack' : 'Stacks'} · {serviceCount(services.length)}
                        </strong>
                        <small className="block">Stand: {time(plan.checked)}</small>
                        {services.length > 0 && (
                            <div className="summary">
                                <span>{services.reduce((sum, s) => sum + s.running, 0)} Container aktiv</span>
                                {skipped < services.length && <span>{proposals(stacks)} mit Updates</span>}
                                {skipped > 0 && <span>{skipped} ohne Versionsprüfung</span>}
                                {notes > 0 && (
                                    <span className="warn">
                                        {notes} {notes === 1 ? 'Hinweis' : 'Hinweise'}
                                    </span>
                                )}
                            </div>
                        )}
                    </div>
                    {project && (
                        <Link className="text-link" href={`/docker/${target.id}`} preserveState preserveScroll>
                            Alle Stacks auf {name(target)}
                        </Link>
                    )}
                    {selected.map((stack) => (
                        <Project
                            key={stack.name}
                            target={target}
                            stack={stack}
                            onReview={(proposal) => setReview({ proposal, checked: plan.checked })}
                        />
                    ))}
                    {!selected.length && (
                        <Empty icon="layers" title={project ? 'Stack nicht mehr vorhanden' : 'Keine Stacks gefunden'}>
                            <p>
                                Der Agent erkennt laufende und gestoppte Compose-Container. Einzelne Container und
                                Projekte ohne Container erscheinen hier nicht.
                            </p>
                        </Empty>
                    )}
                </>
            ) : (
                !busy(target) && (
                    <Empty icon="layers" title="Noch keine Docker-Prüfung">
                        <p>
                            Wähle „Docker prüfen“. Der Agent erkennt Compose-Stacks auf dem Gast und sucht in den
                            Registries nach neuen Images.
                        </p>
                    </Empty>
                )
            )}
            {deploy && <Deploy target={target} close={() => setDeploy(false)} />}
            {review && (
                <Approval
                    title={major ? 'Major-Update freigeben' : 'Docker-Update freigeben'}
                    target={target}
                    task={{ action: major ? 'compose_major' : 'compose_update', plan: review.proposal.id }}
                    label={major ? 'Major-Update starten' : 'Update starten'}
                    major={major}
                    close={() => setReview(undefined)}
                    stale={!stacks.some((s) => s.updates.some((p) => p.id === review.proposal.id && p.major === major))}
                >
                    <p>
                        {serviceCount(review.proposal.changes.length)} · Geprüft: {time(review.checked)}
                    </p>
                    {review.proposal.changes.some((c) => c.source) && (
                        <p>Der Agent passt die angegebenen Dateien auf dem Gast an.</p>
                    )}
                    <div className="review" tabIndex={0} role="region" aria-label="Geplante Änderungen">
                        <ImageChanges list={review.proposal.changes} />
                    </div>
                </Approval>
            )}
        </>
    );
}
