import i18n from 'i18next';
import { translateMessage } from '@/messages';
import type { Job, Outcome, Package, Stack, Target } from '@/types/fleet';

function formats(language: string) {
    const weekday = new Intl.DateTimeFormat(language, { weekday: 'short' });
    return {
        date: new Intl.DateTimeFormat(language, {
            day: '2-digit',
            month: '2-digit',
            hour: '2-digit',
            minute: '2-digit',
        }),
        collator: new Intl.Collator(language, { numeric: true }),
        // Schedules use ISO weekday numbers. January 1, 2024 was a Monday.
        days: Array.from({ length: 7 }, (_, index) => weekday.format(new Date(2024, 0, index + 1))),
    };
}

let format = formats(i18n.language);
i18n.on('languageChanged', (language) => {
    format = formats(language);
});

export function configHeaders(revision: string) {
    return { 'X-Updater-Config': revision };
}

export function time(seconds: number) {
    return format.date.format(seconds * 1000);
}

export function weekdays() {
    return format.days;
}

export function name(target: Target) {
    return target.label || target.report.hostname || target.host;
}

export function sorted(targets: Target[]) {
    return [...targets].sort((a, b) => format.collator.compare(name(a), name(b)));
}

export function matches(target: Target, query: string) {
    return [target.host, target.label, target.report.hostname].some((value) => value.toLowerCase().includes(query));
}

export function busy({ queued, report: { state } }: Target) {
    return !!(queued || state.running || state.pending_ack);
}

export function available(target: Target) {
    return target.online && !busy(target);
}

export function projects(target: Target) {
    return target.report.state.compose?.projects ?? [];
}

export function matchesStack(stack: Stack, term: string) {
    return (
        stack.name.toLowerCase().includes(term) ||
        stack.services.some((service) => `${service.name} ${service.image}`.toLowerCase().includes(term))
    );
}

export function containers(stack: Stack) {
    let running = 0;
    let count = 0;
    for (const service of stack.services) {
        running += service.running;
        count += service.replicas;
    }
    return { running, count };
}

export function pending({ report: { state } }: Target) {
    const packages = state.plan?.packages;
    return (packages?.updates.length ?? 0) + (packages?.removals?.length ?? 0);
}

export function securityUpdates(updates: Package[]) {
    const count = updates.filter((pkg) => pkg.security).length;
    return i18n.t('common.security', { count });
}

export function proposals(stacks: Stack[]) {
    // Regular and major offers can refer to the same service.
    return stacks.reduce(
        (sum, stack) => sum + new Set(stack.updates.flatMap((p) => p.changes.map((c) => c.service))).size,
        0,
    );
}

export function jobTitle({ action }: Job) {
    switch (action.kind) {
        case 'agent_update':
            return i18n.t('tasks.agent_update', { version: action.version });
        case 'maintenance':
            return i18n.t(`tasks.${action.mode}`, { name: action.name });
        case 'preview':
            return i18n.t('tasks.preview', { name: action.package });
        case 'start_service':
            return i18n.t('tasks.start_service', { name: action.unit });
        case 'start_stack':
            return i18n.t('tasks.start_stack', {
                name: action.service ? `${action.project}/${action.service}` : action.project,
            });
        case 'deploy':
            return i18n.t('tasks.deploy', { name: action.project });
        default:
            return i18n.t(`tasks.${action.kind}`);
    }
}

export function current(target: Target) {
    const { running, pending_ack, last } = target.report.state;
    if (running) return { ...running, step: translateMessage(i18n.t, running.step) };
    if (target.queued) return { job: target.queued, step: i18n.t('tasks.queued'), started: null };
    if (pending_ack && last) return { ...last.progress, step: i18n.t('tasks.pending') };
    return null;
}

export function jobResult(target: Target, id: string): Outcome | null {
    const { last, pending_ack } = target.report.state;
    return !pending_ack && last?.progress.job.id === id ? last : null;
}
