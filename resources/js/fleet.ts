import i18n from 'i18next';
import { translateMessage } from '@/messages';
import type { Appliance, ApplianceKind, Fleet, Job, Outcome, Package, Stack, System, Target } from '@/types/fleet';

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

export const devices = {
    opnsense: { name: 'OPNsense', protocol: 'HTTPS', port: 443 },
    home_assistant: { name: 'Home Assistant OS', protocol: 'WSS', port: 443 },
    truenas: { name: 'TrueNAS CE', protocol: 'WSS', port: 443 },
    unraid_ssh: { name: 'Unraid', protocol: 'SSH', port: 22 },
    unraid: { name: 'Unraid', protocol: 'HTTPS', port: 443 },
    dsm_https: { name: 'Synology DSM', protocol: 'HTTPS', port: 5001 },
    dsm: { name: 'Synology DSM', protocol: 'SNMPv3', port: 161 },
    pfsense: { name: 'pfSense', protocol: 'SSH', port: 22 },
    openwrt: { name: 'OpenWrt', protocol: 'SSH', port: 22 },
} satisfies Record<ApplianceKind, { name: string; protocol: string; port: number }>;

export function systems(fleet: Fleet): System[] {
    return [...fleet.targets, ...fleet.appliances];
}

export function lastRun(target: System) {
    return 'online' in target ? target.report.state.last : target.report.last;
}

export function deviceUpdates(target: Appliance) {
    return target.report.inventory.components.filter((item) =>
        ['download', 'downloading', 'ready', 'manual', 'advisory'].includes(item.status),
    ).length;
}

export function name(target: System) {
    return target.label || ('online' in target && target.report.hostname) || target.host;
}

export function sorted<T extends System>(targets: T[]) {
    return [...targets].sort((a, b) => format.collator.compare(name(a), name(b)));
}

export function matches(target: System, query: string) {
    const system = 'online' in target ? target.report.hostname : devices[target.report.kind].name;
    return [target.host, target.label, system].some((value) => value.toLowerCase().includes(query));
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
        case 'appliance_download':
            return i18n.t('tasks.appliance_download', { version: action.version });
        case 'appliance_upgrade':
            return i18n.t('tasks.appliance_upgrade', { name: action.name, from: action.from, to: action.to });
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

export function current(target: System) {
    if (!('online' in target)) {
        const { running } = target.report;
        return running && { ...running, step: translateMessage(i18n.t, running.step) };
    }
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
