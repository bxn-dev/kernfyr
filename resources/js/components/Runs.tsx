import { Link } from '@inertiajs/react';
import { jobTitle, name, results, time } from '@/fleet';
import type { Activity, Run, Target } from '@/types/fleet';
import { Empty } from './Controls';
import { Icon } from './Icon';
import { Changes } from './Operations';

export function ActivityChart({ activity }: { activity: Activity[] }) {
    const now = new Date();
    const days = new Map<string, { label: string; ok: number; issues: number }>();
    for (let i = 13; i >= 0; i--) {
        const day = new Date(now.getFullYear(), now.getMonth(), now.getDate() - i);
        days.set(day.toDateString(), { label: day.toLocaleDateString('de-DE'), ok: 0, issues: 0 });
    }
    let ok = 0;
    let issues = 0;
    for (const { recorded, result } of activity) {
        const day = days.get(new Date(recorded * 1000).toDateString());
        if (!day) continue;
        if (result === 'success') {
            day.ok++;
            ok++;
        } else {
            day.issues++;
            issues++;
        }
    }
    const series = [...days.values()];
    const peak = Math.max(1, ...series.map((d) => d.ok + d.issues));
    return (
        <section className="activity">
            <Link href="/verlauf" className="between">
                <span className="eyebrow">Alle Systeme · 14 Tage</span>
                <Icon icon="arrow" size={16} />
            </Link>
            <strong>
                {ok + issues} {ok + issues === 1 ? 'Lauf' : 'Läufe'}
            </strong>
            <svg
                role="img"
                aria-label="Läufe pro Tag, letzter Balken heute"
                viewBox="0 0 165 44"
                preserveAspectRatio="none"
            >
                {series.map((day, i) => (
                    <g key={day.label} transform={`translate(${i * 12} 0)`}>
                        <title>
                            {day.label}: {day.ok} erfolgreich, {day.issues} mit Problemen
                        </title>
                        <rect width="9" height="44" fill="#192024" />
                        <rect
                            width="9"
                            y={44 - (44 * (day.ok + day.issues)) / peak}
                            height={(44 * day.issues) / peak}
                            fill="var(--color-fail)"
                        />
                        <rect
                            width="9"
                            y={44 - (44 * day.ok) / peak}
                            height={(44 * day.ok) / peak}
                            fill="var(--color-ok)"
                        />
                    </g>
                ))}
            </svg>
            <small>
                {ok} erfolgreich · {issues} mit Problemen
            </small>
        </section>
    );
}

export function Runs({ runs, targets }: { runs: Run[]; targets?: Target[] }) {
    if (!runs.length)
        return (
            <Empty icon="clock" title="Noch keine Läufe">
                <p>Hier erscheinen abgeschlossene Prüfungen und Updates.</p>
            </Empty>
        );
    const names = new Map(targets?.map((t) => [t.id, name(t)]));
    return (
        <div className="runs">
            {runs.map(({ target, outcome }) => {
                const { progress, finished, result, images } = outcome;
                const seconds = Math.max(0, finished - progress.started);
                const stack = progress.job.action.kind.startsWith('compose_') && images?.[0]?.project;
                return (
                    <details key={progress.job.id}>
                        <summary>
                            <span className={`toolbar ${result}`}>
                                <Icon icon={result === 'success' ? 'confirm' : 'warning'} size={15} />
                                {results[result]}
                            </span>
                            <strong>
                                {targets && `${names.get(target) ?? 'Entfernt'} · `}
                                {jobTitle(progress.job)}
                                {stack && ` · ${stack}`}
                            </strong>
                            <small>{seconds ? `${seconds} s` : '< 1 s'}</small>
                            <time dateTime={new Date(finished * 1000).toISOString()}>{time(finished)}</time>
                            <Icon icon="next" size={15} />
                        </summary>
                        <div className="run-body">
                            <Changes outcome={outcome} />
                            {targets && names.has(target) && (
                                <Link className="text-link" href={`/systeme/${target}/laeufe`}>
                                    Zum System
                                </Link>
                            )}
                        </div>
                    </details>
                );
            })}
        </div>
    );
}
