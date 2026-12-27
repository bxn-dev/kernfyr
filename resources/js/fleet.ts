import type { Job, Outcome, Package, Stack, Target } from '@/types/fleet';

const date = new Intl.DateTimeFormat('de-DE', { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' });

export function configHeaders(revision: string) {
    return { 'X-Updater-Config': revision };
}

export function time(seconds: number) {
    return date.format(seconds * 1000);
}

export function name(target: Target) {
    return target.label || target.report.hostname || target.host;
}

const collator = new Intl.Collator('de', { numeric: true });

export function sorted(targets: Target[]) {
    return [...targets].sort((a, b) => collator.compare(name(a), name(b)));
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
    return `${count} ${count === 1 ? 'Sicherheitsupdate' : 'Sicherheitsupdates'}`;
}

export function proposals(stacks: Stack[]) {
    // Regular and major offers can refer to the same service.
    return stacks.reduce(
        (sum, stack) => sum + new Set(stack.updates.flatMap((p) => p.changes.map((c) => c.service))).size,
        0,
    );
}

export const results = { success: 'Erfolgreich', error: 'Fehlgeschlagen', unknown: 'Unklar' };

export function jobTitle({ action }: Job) {
    switch (action.kind) {
        case 'maintenance':
            return `${action.name} · ${action.mode === 'check' ? 'Prüfung' : 'Update'}`;
        case 'scan':
            return 'Paketprüfung';
        case 'upgrade':
            return 'Paketupdate';
        case 'compose_scan':
            return 'Docker-Prüfung';
        case 'compose_update':
            return 'Stack-Update';
        case 'compose_major':
            return 'Major-Update';
        case 'inventory':
            return 'Bestandsaufnahme';
        case 'preview':
            return `Installation prüfen · ${action.package}`;
        case 'install':
            return 'Paketinstallation';
        case 'start_service':
            return `Dienst starten · ${action.unit}`;
        case 'start_stack':
            return `Container starten · ${action.project}${action.service ? `/${action.service}` : ''}`;
        case 'deploy':
            return `Stack bereitstellen · ${action.project}`;
    }
}

export function current(target: Target) {
    const { running, pending_ack, last } = target.report.state;
    if (running) return { job: running.job, step: running.step, started: running.started };
    if (target.queued) return { job: target.queued, step: 'An Agent gesendet', started: null };
    if (pending_ack && last) return { ...last.progress, step: 'Bestätigung ausstehend' };
    return null;
}

export function jobResult(target: Target, id: string): Outcome | null {
    const { last, pending_ack } = target.report.state;
    return !pending_ack && last?.progress.job.id === id ? last : null;
}
