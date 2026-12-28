import { Head } from '@inertiajs/react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Runs } from '@/components/Runs';
import { name, sorted, systems } from '@/fleet';
import type { Fleet, Run } from '@/types/fleet';

export default function History({ fleet, runs }: { fleet: Fleet; runs: Run[] }) {
    const { t } = useTranslation();
    const [filter, setFilter] = useState('');
    const targets = sorted(systems(fleet));
    const system = targets.find((target) => target.id === filter);
    const selected = system ? runs.filter((run) => run.target === system.id) : runs;
    return (
        <main id="content">
            <Head title={t('nav.History')} />
            <div className="page-title between">
                <div className="page-meta">
                    <h1>{t('nav.History')}</h1>
                    <span>
                        {t('runs.lastMonth')} · {t('runs.count', { count: selected.length })}
                    </span>
                </div>
                <select
                    className="mt-0 w-auto max-w-full"
                    value={system?.id ?? ''}
                    aria-label={t('runs.filter')}
                    onChange={(e) => setFilter(e.target.value)}
                >
                    <option value="">{t('common.allSystems')}</option>
                    {targets.map((t) => (
                        <option value={t.id} key={t.id}>
                            {name(t)}
                        </option>
                    ))}
                </select>
            </div>
            <section className="history" aria-label={t('runs.completed')}>
                <Runs targets={targets} runs={selected} />
            </section>
        </main>
    );
}
