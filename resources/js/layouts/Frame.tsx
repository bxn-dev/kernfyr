import { Link, router, usePage, usePoll } from '@inertiajs/react';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import {
    Brand,
    ConnectionIssue,
    ConnectionWarning,
    LivePaused,
    productName,
    SkipLink,
    WaitingForAgent,
} from '@/components/Controls';
import { Icon } from '@/components/Icon';
import { busy, jobTitle, name, results } from '@/fleet';
import type { Fleet, Run } from '@/types/fleet';

const navigation = [
    ['Overview', '/', 'Systeme', 'monitor'],
    ['Docker', '/docker', 'Docker', 'layers'],
    ['Inventory', '/inventar', 'Inventar', 'database'],
    ['Jobs', '/jobs', 'Jobs', 'jobs'],
    ['History', '/verlauf', 'Verlauf', 'clock'],
    ['Settings', '/einstellungen', 'Einstellungen', 'settings'],
] as const;

function Refresh({ interval, revision }: { interval: number; revision: string }) {
    const cancel = useRef<() => void>(undefined);
    const oldest = usePage<{ runs?: Run[] }>().props.runs?.at(-1)?.recorded;
    usePoll(
        interval,
        () => ({
            only: ['fleet', 'activity', 'runs'],
            headers: {
                'X-Updater-Revision': revision,
                ...(oldest !== undefined && { 'X-Updater-Oldest-Run': String(oldest) }),
            },
            onCancelToken: (token) => {
                cancel.current = token.cancel;
            },
            onFinish: () => {
                cancel.current = undefined;
            },
            showProgress: false,
        }),
        { background: 'pause', mode: 'rest' },
    );
    // A previous response must never replace a newer snapshot after a form submission.
    useEffect(() => () => cancel.current?.(), []);
    return null;
}

function Notices({ fleet }: { fleet: Fleet }) {
    const { flash } = usePage();
    const [message, show] = useState('');
    const previous = useRef(fleet);
    useEffect(() => {
        const ids = new Map(previous.current.targets.map((t) => [t.id, t.report.state.last?.progress.job.id]));
        const finished = fleet.targets.filter((t) => {
            const last = t.report.state.last;
            return last && ids.has(t.id) && ids.get(t.id) !== last.progress.job.id;
        });
        previous.current = fleet;
        if (typeof flash.notice === 'string') {
            show(flash.notice);
        } else if (finished.length > 1) {
            show(`${finished.length} Aufträge abgeschlossen. Details im Verlauf.`);
        } else if (finished.length === 1) {
            const last = finished[0].report.state.last!;
            show(`${name(finished[0])} · ${jobTitle(last.progress.job)}: ${results[last.result]}`);
        }
    }, [fleet, flash.notice]);
    useEffect(() => {
        if (!message) return;
        const timer = setTimeout(() => show(''), 4500);
        return () => clearTimeout(timer);
    }, [message]);
    return (
        <div role="status" className="toast">
            {message}
        </div>
    );
}

export default function Frame({ children }: { children: ReactNode }) {
    const {
        component,
        props: { fleet },
    } = usePage<{ fleet?: Fleet }>();
    const [issue, setIssue] = useState('');
    const [paused, setPaused] = useState(false);
    const [waiting, setWaiting] = useState(false);
    const [visiting, setVisiting] = useState(false);
    useEffect(() => {
        const off = [
            router.on('start', ({ detail: { visit } }) => {
                if (!visit.async) setVisiting(true);
            }),
            router.on('finish', ({ detail: { visit } }) => {
                if (!visit.async) setVisiting(false);
            }),
            router.on('success', () => setIssue('')),
            router.on('networkError', (event) => {
                event.preventDefault();
                setIssue('Zentrale nicht erreichbar. Prüfe die Verbindung und den letzten Auftrag.');
            }),
            router.on('httpException', (event) => {
                event.preventDefault();
                const { status, headers } = event.detail.response;
                setIssue(
                    headers['x-csrf-error'] || status === 419
                        ? 'Sitzung abgelaufen. Lade die Seite vor dem nächsten Versuch neu.'
                        : `Die Zentrale antwortet mit Fehler ${status}. Prüfe den letzten Auftrag.`,
                );
            }),
        ];
        return () => off.forEach((remove) => remove());
    }, []);

    const interval = fleet?.targets.some((target) => target.online && busy(target)) ? 900 : 3500;
    return (
        <ConnectionIssue.Provider value={issue}>
            <div className={paused ? 'paused' : undefined}>
                {fleet && (
                    <>
                        <SkipLink to="content">Zum Inhalt</SkipLink>
                        <header className="masthead">
                            <Link href="/" className="home" aria-label={`${productName} · Systeme`}>
                                <Brand />
                            </Link>
                            <nav aria-label="Hauptnavigation">
                                {navigation.map(([page, href, label, icon]) => (
                                    <Link key={page} href={href} aria-current={page === component ? 'page' : undefined}>
                                        <Icon icon={icon} />
                                        {label}
                                    </Link>
                                ))}
                            </nav>
                            <div className="toolbar">
                                {paused && (
                                    <button
                                        className="plain square"
                                        title="Daten aktualisieren"
                                        aria-label="Daten aktualisieren"
                                        onClick={() => router.reload()}
                                    >
                                        <Icon icon="reload" />
                                    </button>
                                )}
                                <button
                                    className="plain toggle-live"
                                    aria-pressed={!paused}
                                    aria-label="Live-Aktualisierung"
                                    title={paused ? 'Live-Aktualisierung fortsetzen' : 'Live-Aktualisierung pausieren'}
                                    onClick={() => {
                                        if (paused) router.reload();
                                        setPaused(!paused);
                                    }}
                                >
                                    <i className={`dot ${!paused && !issue ? 'good' : ''}`} />
                                    {paused ? 'Pause' : issue ? 'Getrennt' : 'Live'}{' '}
                                    <Icon icon={paused ? 'play' : 'pause'} size={13} />
                                </button>
                                <Link
                                    as="button"
                                    className="plain square"
                                    method="post"
                                    href="/abmelden"
                                    title="Abmelden"
                                    aria-label="Abmelden"
                                >
                                    <Icon icon="power" size={18} />
                                </Link>
                            </div>
                        </header>
                        {!visiting && (!paused || waiting) && (
                            <Refresh key={interval} interval={interval} revision={fleet.revision} />
                        )}
                        <Notices fleet={fleet} />
                    </>
                )}
                <ConnectionWarning />
                <LivePaused.Provider value={paused}>
                    <WaitingForAgent.Provider value={setWaiting}>{children}</WaitingForAgent.Provider>
                </LivePaused.Provider>
            </div>
        </ConnectionIssue.Provider>
    );
}
