import { Head, Link, useForm } from '@inertiajs/react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Empty, ErrorMessage } from '@/components/Controls';
import { Icon } from '@/components/Icon';
import { GroupEditor, groups, JobEditor, zone } from '@/components/JobEditor';
import { configHeaders, current, name, sorted, time, weekdays } from '@/fleet';
import type { Fleet, Rule, Scope, Target } from '@/types/fleet';

function Batch({ batch, targets }: { batch: NonNullable<Rule['last']>; targets: Target[] }) {
    const { t } = useTranslation();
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
                <span>{t('jobs.complete', { ok, total: entries.length })}</span>
            </summary>
            {entries.map(([key, { state }]) => {
                const target = targets.find((t) => t.id === key);
                const job = target && current(target);
                return (
                    <div className="between" key={key}>
                        {target ? (
                            <Link className="text-link" href={`/systeme/${key}/laeufe`}>
                                {name(target)}
                                {key === batch.pilot && ` · ${t('jobs.pilot')}`}
                            </Link>
                        ) : (
                            <span>{t('runs.removed')}</span>
                        )}
                        {state === 'sent' && job && job.job.id === batch.targets[key].job && <code>{job.step}</code>}
                        <span className={state}>{t(`batch.${state}`)}</span>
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
    const { t } = useTranslation();
    if (!schedule)
        return (
            <span className="toolbar text-muted">
                <Icon icon="clock" size={15} />
                {t('jobs.manual')}
            </span>
        );
    const rhythm =
        schedule.days.length === 7 ? t('jobs.daily') : schedule.days.map((d) => weekdays()[d - 1]).join(', ');
    return (
        <div>
            <span>
                {rhythm} · <code>{schedule.time}</code> <small>{schedule.zone}</small>
            </span>
            <small className={`block ${paused ? 'warn' : ''}`}>
                {paused
                    ? t('jobs.paused')
                    : next
                      ? t(schedule.zone !== zone ? 'jobs.nextLocal' : 'jobs.next', { time: time(next) })
                      : t('jobs.noStart')}
            </small>
        </div>
    );
}

function Summary({ scope, title }: { scope: Scope | null; title: string }) {
    const { t } = useTranslation();
    if (!scope) return null;
    return (
        <p>
            <b>{title}:</b>{' '}
            {scope.kind === 'all'
                ? t('jobs.all')
                : scope.kind === 'except'
                  ? t('jobs.except', { names: scope.names.join(', ') })
                  : scope.names.join(', ')}
        </p>
    );
}

function JobRow({ fleet, id, rule, edit }: { fleet: Fleet; id: string; rule: Rule; edit: () => void }) {
    const { t } = useTranslation();
    const { spec, paused, last } = rule;
    const active = Object.values(last?.targets ?? {}).some((item) => item.state === 'sent' || item.state === 'waiting');
    const group = spec.group ? fleet.automation.groups[spec.group] : null;
    const empty = !(group?.targets ?? fleet.targets).length;
    const form = useForm({ id, action: 'run' });
    const pause = paused ? t('jobs.resume') : t('jobs.pause');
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
                        {group?.name ?? t('jobs.all')} · {spec.mode === 'check' ? t('jobs.check') : t('apt.update')}
                        {spec.pilot && ` · ${t('jobs.pilot')}`}
                    </p>
                </div>
                <Timing rule={rule} />
                <div className="toolbar">
                    <button disabled={active || empty || form.processing} onClick={() => run('run')}>
                        <Icon icon={active ? 'pulse' : 'play'} />
                        {active ? t('map.running') : t('common.start')}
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
                        title={t('jobs.edit')}
                        aria-label={t('jobs.editName', { name: spec.name })}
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
    const { t, i18n } = useTranslation();
    const [editor, setEditor] = useState<{ type: 'rule' | 'group'; id?: string }>();
    const close = () => setEditor(undefined);
    const rules = Object.entries(fleet.automation.rules).sort(
        ([, a], [, b]) =>
            (a.next ?? Infinity) - (b.next ?? Infinity) || a.spec.name.localeCompare(b.spec.name, i18n.language),
    );
    return (
        <main id="content">
            <Head title={t('nav.Jobs')} />
            <div className="page-title between">
                <div className="page-meta">
                    <h1>{t('nav.Jobs')}</h1>
                    <span>{t('jobs.count', { count: rules.length })}</span>
                </div>
                <button className="primary" onClick={() => setEditor({ type: 'rule' })}>
                    <Icon icon="plus" />
                    {t('jobs.create')}
                </button>
            </div>
            <div className="planner">
                <aside>
                    <h2>{t('jobs.groups')}</h2>
                    <div className="group-row">
                        <h3>
                            {t('jobs.all')} <small>{fleet.targets.length}</small>
                        </h3>
                        <p>{t('jobs.everySystem')}</p>
                    </div>
                    {groups(fleet, i18n.language).map(([id, group]) => {
                        const members = sorted(fleet.targets.filter((t) => group.targets.includes(t.id)));
                        return (
                            <div key={id} className="group-row">
                                <div className="between">
                                    <h3>
                                        {group.name} <small>{members.length}</small>
                                    </h3>
                                    <button
                                        className="plain square"
                                        title={t('jobs.editGroup')}
                                        aria-label={t('jobs.editGroupName', { name: group.name })}
                                        onClick={() => setEditor({ type: 'group', id })}
                                    >
                                        <Icon icon="edit" />
                                    </button>
                                </div>
                                <p>{members.map(name).join(', ') || t('jobs.noSystems')}</p>
                            </div>
                        );
                    })}
                    <button className="mt-4" onClick={() => setEditor({ type: 'group' })}>
                        <Icon icon="plus" />
                        {t('jobs.createGroup')}
                    </button>
                </aside>
                <section aria-label={t('jobs.title')}>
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
                        <Empty icon="jobs" title={t('jobs.empty')}>
                            <p>{t('jobs.hint')}</p>
                        </Empty>
                    )}
                </section>
            </div>
            {editor?.type === 'group' && <GroupEditor fleet={fleet} id={editor.id} close={close} />}
            {editor?.type === 'rule' && <JobEditor fleet={fleet} id={editor.id} close={close} />}
        </main>
    );
}
