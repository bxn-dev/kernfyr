import { Head } from '@inertiajs/react';
import { useState } from 'react';
import { Runs } from '@/components/Runs';
import { name, sorted } from '@/fleet';
import type { Fleet, Run } from '@/types/fleet';

export default function History({ fleet, runs }: { fleet: Fleet; runs: Run[] }) {
    const [filter, setFilter] = useState('');
    const system = fleet.targets.find((target) => target.id === filter);
    const selected = system ? runs.filter((run) => run.target === system.id) : runs;
    return (
        <main id="content">
            <Head title="Verlauf" />
            <div className="page-title between">
                <div className="page-meta">
                    <h1>Verlauf</h1>
                    <span>
                        Letzte 30 Tage · {selected.length} {selected.length === 1 ? 'Lauf' : 'Läufe'}
                    </span>
                </div>
                <select
                    className="mt-0 w-auto max-w-full"
                    value={system?.id ?? ''}
                    aria-label="Verlauf nach System filtern"
                    onChange={(e) => setFilter(e.target.value)}
                >
                    <option value="">Alle Systeme</option>
                    {sorted(fleet.targets).map((t) => (
                        <option value={t.id} key={t.id}>
                            {name(t)}
                        </option>
                    ))}
                </select>
            </div>
            <section className="history" aria-label="Abgeschlossene Aufträge">
                <Runs targets={fleet.targets} runs={selected} />
            </section>
        </main>
    );
}
