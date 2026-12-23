import { Head, Link, useForm } from '@inertiajs/react';
import { useState } from 'react';
import { Empty, ErrorMessage } from '@/components/Controls';
import { Icon } from '@/components/Icon';
import { days, GroupEditor, groups, JobEditor, zone } from '@/components/JobEditor';
import { configHeaders, current, name, sorted, time } from '@/fleet';
import type { BatchState, Fleet, Rule, Scope, Target } from '@/types/fleet';

const states: Record<BatchState, string> = {
    waiting: 'Wartet',
    sent: 'Gestartet',
    success: 'Erfolgreich',
    error: 'Fehler',
    unknown: 'Unklar',
    missed: 'Verpasst',
    blocked: 'Angehalten',
    unsupported: 'Agent zu alt',
};

function Batch({ batch, targets }: { batch: NonNullable<Rule['last']>; targets: Target[] }) {
    const entries = Object.entries(batch.targets);
    const ok = entries.filter(([, item]) => item.state === 'success').length;
    return (
        <details className="batch">
            <summary>
                <Icon icon="next" size={14} />
                <span>{time(batch.started)}</span>
                <div className="trail" aria-hidden="true">
                    {entries.map(([key, { state }]) => (
                        <i key={key} className={state} />
                    ))}
                </div>
                <span>
                    {ok}/{entries.length} erfolgreich
                </span>
            </summary>
            {entries.map(([key, { state }]) => {
                const target = targets.find((t) => t.id === key);
                const job = target && current(target);
                return (
                    <div className="between" key={key}>
                        {target ? (
                            <Link className="text-link" href={`/systeme/${key}/laeufe`}>
                                {name(target)}
                                {key === batch.pilot && ' · Vorabtest'}
                            </Link>
                        ) : (
                            <span>Entfernt</span>
                        )}
                        {state === 'sent' && job && job.job.id === batch.targets[key].job && <code>{job.step}</code>}
                        <span className={state}>{states[state]}</span>
                    </div>
                );
            })}
        </details>
    );
}

function Timing({
    rule: {
        spec: { schedule },
        next,
        paused,
    },
}: {
    rule: Rule;
}) {
    if (!schedule)
        return (
            <span className="toolbar text-muted">
                <Icon icon="clock" size={15} />
                Manuell
            </span>
        );
    const rhythm = schedule.days.length === 7 ? 'Täglich' : schedule.days.map((d) => days[d - 1]).join(', ');
    return (
        <div>
            <span>
                {rhythm} · <code>{schedule.time}</code> <small>{schedule.zone}</small>
            </span>
            <small className={`block ${paused ? 'warn' : ''}`}>
                {paused
                    ? 'Zeitplan pausiert'
                    : next
                      ? `Nächster Start: ${time(next)}${schedule.zone !== zone ? ' lokal' : ''}`
                      : 'Kein Start geplant'}
            </small>
        </div>
    );
}

function Summary({ scope, title }: { scope: Scope | null; title: string }) {
    if (!scope) return null;
    return (
        <p>
            <b>{title}:</b>{' '}
            {scope.kind === 'all' ? 'Alle' : `${scope.kind === 'except' ? 'Alle außer ' : ''}${scope.names.join(', ')}`}
        </p>
    );
}

function JobRow({ fleet, id, rule, edit }: { fleet: Fleet; id: string; rule: Rule; edit: () => void }) {
    const { spec, paused, last } = rule;
    const active = Object.values(last?.targets ?? {}).some((item) => item.state === 'sent' || item.state === 'waiting');
    const group = spec.group ? fleet.automation.groups[spec.group] : null;
    const empty = !(group?.targets ?? fleet.targets).length;
    const form = useForm({ id, action: 'run' });
    const pause = paused ? 'Fortsetzen' : 'Pausieren';
    function run(action: 'run' | 'pause') {
        form.transform(() => (action === 'run' ? { action, id } : { action, id, paused: !paused }));
        form.post('/automatisierung', { headers: configHeaders(fleet.config_revision), preserveScroll: true });
    }
    return (
        <article className="job-row">
            <div className="job-meta">
                <div>
                    <h3>{spec.name}</h3>
                    <p>
                        {group?.name ?? 'Alle'} · {spec.mode === 'check' ? 'Nur prüfen' : 'Aktualisieren'}
                        {spec.pilot && ' · Vorabtest'}
                    </p>
                </div>
                <Timing rule={rule} />
                <div className="toolbar">
                    <button disabled={active || empty || form.processing} onClick={() => run('run')}>
                        <Icon icon={active ? 'pulse' : 'play'} />
                        {active ? 'Läuft' : 'Starten'}
                        <span className="sr-only"> · {spec.name}</span>
                    </button>
                    {spec.schedule && (
                        <button
                            className="plain square"
                            title={pause}
                            aria-label={`${pause} · ${spec.name}`}
                            disabled={form.processing}
                            onClick={() => run('pause')}
                        >
                            <Icon icon={paused ? 'play' : 'pause'} />
                        </button>
                    )}
                    <button
                        className="plain square"
                        title="Job bearbeiten"
                        aria-label={`Job ${spec.name} bearbeiten`}
                        disabled={active || form.processing}
                        onClick={edit}
                    >
                        <Icon icon="edit" />
                    </button>
                </div>
            </div>
            <ErrorMessage>{form.errors.action}</ErrorMessage>
            <div className="scope-summary">
                <Summary scope={spec.packages} title="APT" />
                <Summary scope={spec.docker} title="Docker" />
            </div>
            {last && <Batch batch={last} targets={fleet.targets} />}
        </article>
    );
}

export default function Jobs({ fleet }: { fleet: Fleet }) {
    const [editor, setEditor] = useState<{ type: 'rule' | 'group'; id?: string }>();
    const close = () => setEditor(undefined);
    const rules = Object.entries(fleet.automation.rules).sort(
        ([, a], [, b]) => (a.next ?? Infinity) - (b.next ?? Infinity) || a.spec.name.localeCompare(b.spec.name, 'de'),
    );
    return (
        <main id="content">
            <Head title="Jobs" />
            <div className="page-title between">
                <div className="page-meta">
                    <h1>Jobs</h1>
                    <span>
                        {rules.length} {rules.length === 1 ? 'Wartungsjob' : 'Wartungsjobs'}
                    </span>
                </div>
                <button className="primary" onClick={() => setEditor({ type: 'rule' })}>
                    <Icon icon="plus" />
                    Job erstellen
                </button>
            </div>
            <div className="planner">
                <aside>
                    <h2>Gruppen</h2>
                    <div className="group-row">
                        <h3>
                            Alle <small>{fleet.targets.length}</small>
                        </h3>
                        <p>Alle aktuellen und künftigen Systeme</p>
                    </div>
                    {groups(fleet).map(([id, group]) => {
                        const members = sorted(fleet.targets.filter((t) => group.targets.includes(t.id)));
                        return (
                            <div key={id} className="group-row">
                                <div className="between">
                                    <h3>
                                        {group.name} <small>{members.length}</small>
                                    </h3>
                                    <button
                                        className="plain square"
                                        title="Gruppe bearbeiten"
                                        aria-label={`Gruppe ${group.name} bearbeiten`}
                                        onClick={() => setEditor({ type: 'group', id })}
                                    >
                                        <Icon icon="edit" />
                                    </button>
                                </div>
                                <p>{members.map(name).join(', ') || 'Keine Systeme'}</p>
                            </div>
                        );
                    })}
                    <button className="mt-4" onClick={() => setEditor({ type: 'group' })}>
                        <Icon icon="plus" />
                        Gruppe erstellen
                    </button>
                </aside>
                <section aria-label="Wartungsjobs">
                    {rules.length ? (
                        rules.map(([id, rule]) => (
                            <JobRow
                                key={id}
                                fleet={fleet}
                                id={id}
                                rule={rule}
                                edit={() => setEditor({ type: 'rule', id })}
                            />
                        ))
                    ) : (
                        <Empty icon="jobs" title="Noch keine Jobs">
                            <p>Prüfe einzelne Pakete täglich oder aktualisiere eine Gruppe jede Woche.</p>
                        </Empty>
                    )}
                </section>
            </div>
            {editor?.type === 'group' && <GroupEditor fleet={fleet} id={editor.id} close={close} />}
            {editor?.type === 'rule' && <JobEditor fleet={fleet} id={editor.id} close={close} />}
        </main>
    );
}
