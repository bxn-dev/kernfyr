import { Link, router, usePage, usePoll } from '@inertiajs/react';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { Brand, ConnectionIssue, ConnectionWarning, productName, SkipLink } from '@/components/Controls';
import { Icon } from '@/components/Icon';
import { busy, jobTitle, lastRun, name, systems } from '@/fleet';
import { translateMessage } from '@/messages';
import type { Fleet, Outcome, Run } from '@/types/fleet';

const navigation = [
    ['Overview', '/', 'monitor'],
    ['Docker', '/docker', 'layers'],
    ['Inventory', '/inventar', 'database'],
    ['Jobs', '/jobs', 'jobs'],
    ['History', '/verlauf', 'clock'],
    ['Settings', '/einstellungen', 'settings'],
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
    const { t } = useTranslation();
    const { flash } = usePage();
    const [message, show] = useState<string | number | { system: string; last: Outcome }>('');
    const previous = useRef(fleet);
    useEffect(() => {
        const ids = new Map(systems(previous.current).map((t) => [t.id, lastRun(t)?.progress.job.id]));
        const finished = systems(fleet).filter((t) => {
            const last = lastRun(t);
            return last && ids.has(t.id) && ids.get(t.id) !== last.progress.job.id;
        });
        previous.current = fleet;
        if (typeof flash.notice === 'string') {
            show(flash.notice);
        } else if (finished.length > 1) {
            show(finished.length);
        } else if (finished.length === 1) {
            const last = lastRun(finished[0])!;
            show({ system: name(finished[0]), last });
        }
    }, [fleet, flash.notice]);
    useEffect(() => {
        if (!message) return;
        const timer = setTimeout(() => show(''), 4500);
        return () => clearTimeout(timer);
    }, [message]);
    return (
        <div role="status" className="toast">
            {typeof message === 'string'
                ? translateMessage(t, message)
                : typeof message === 'number'
                  ? t('connection.finished', { count: message })
                  : `${message.system} · ${jobTitle(message.last.progress.job)}: ${t(`common.${message.last.result}`)}`}
        </div>
    );
}

export default function Frame({ children }: { children: ReactNode }) {
    const { t } = useTranslation();
    const {
        component,
        props: { fleet },
    } = usePage<{ fleet?: Fleet }>();
    const [issue, setIssue] = useState<'network' | 'expired' | number | null>(null);
    const [visiting, setVisiting] = useState(false);
    useEffect(() => {
        const off = [
            router.on('start', ({ detail: { visit } }) => {
                if (!visit.async) setVisiting(true);
            }),
            router.on('finish', ({ detail: { visit } }) => {
                if (!visit.async) setVisiting(false);
            }),
            router.on('success', () => setIssue(null)),
            router.on('networkError', (event) => {
                event.preventDefault();
                setIssue('network');
            }),
            router.on('httpException', (event) => {
                event.preventDefault();
                const { status, headers } = event.detail.response;
                setIssue(headers['x-csrf-error'] || status === 419 ? 'expired' : status);
            }),
        ];
        return () => off.forEach((remove) => remove());
    }, []);

    const interval =
        fleet?.targets.some((target) => target.online && busy(target)) ||
        fleet?.appliances.some((device) => device.report.running)
            ? 900
            : 3500;
    const warning =
        typeof issue === 'number' ? t('connection.http', { status: issue }) : issue ? t(`connection.${issue}`) : '';
    return (
        <ConnectionIssue.Provider value={warning}>
            {fleet && (
                <>
                    <SkipLink to="content">{t('nav.skip')}</SkipLink>
                    <header className="masthead">
                        <Link href="/" className="home" aria-label={`${productName} · ${t('nav.Overview')}`}>
                            <Brand />
                        </Link>
                        <nav aria-label={t('nav.main')}>
                            {navigation.map(([page, href, icon]) => (
                                <Link key={page} href={href} aria-current={page === component ? 'page' : undefined}>
                                    <Icon icon={icon} />
                                    {t(`nav.${page}`)}
                                </Link>
                            ))}
                        </nav>
                        <Link
                            as="button"
                            className="plain square ml-auto"
                            method="post"
                            href="/abmelden"
                            title={t('nav.logout')}
                            aria-label={t('nav.logout')}
                        >
                            <Icon icon="power" size={18} />
                        </Link>
                    </header>
                    {!visiting && <Refresh key={interval} interval={interval} revision={fleet.revision} />}
                    <Notices fleet={fleet} />
                </>
            )}
            <ConnectionWarning />
            {children}
        </ConnectionIssue.Provider>
    );
}
