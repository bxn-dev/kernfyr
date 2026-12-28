export type Package = { name: string; arch: string; from: string | null; to: string; security: boolean };
export type Removal = { name: string; arch: string; version: string };
export type Plan = {
    id: string;
    checked: number;
    packages: {
        method: 'upgrade' | 'full_upgrade' | 'selected' | 'install' | 'autoremove';
        updates: Package[];
        removals?: Removal[];
        held: string[];
        kept: string[];
    };
};
export type ImageChange = {
    project: string;
    service: string;
    from: string;
    to: string;
    previous: string;
    digest: string;
    source: string | null;
};
export type Proposal = { id: string; major: boolean; changes: ImageChange[] };
export type Stack = {
    name: string;
    basis: string;
    services: {
        name: string;
        image: string;
        running: number;
        replicas: number;
        digest: string;
        note: string | null;
        skipped: boolean;
    }[];
    updates: Proposal[];
};
export type AptPolicy = { allow_removals: boolean; autoremove: boolean; autoclean: boolean };
export type Scope = { kind: 'all' } | { kind: 'only' | 'except'; names: string[] };
export type Group = { name: string; targets: string[] };
export type Spec = {
    name: string;
    group: string | null;
    pilot: boolean;
    mode: 'check' | 'apply';
    packages: Scope | null;
    docker: Scope | null;
    schedule: { days: number[]; time: string; zone: string; minutes: number } | null;
};
export type BatchState = 'waiting' | 'sent' | 'success' | 'error' | 'unknown' | 'missed' | 'blocked' | 'unsupported';
export type Rule = {
    spec: Spec;
    paused: boolean;
    next: number | null;
    last: {
        started: number;
        until: number | null;
        pilot: string | null;
        targets: Record<string, { state: BatchState; job?: string | null }>;
    } | null;
};
export type Automation = {
    allow_major: boolean;
    apt: AptPolicy;
    groups: Record<string, Group>;
    rules: Record<string, Rule>;
};
type AgentUpdate = { version: string; arch: string; size: number; sha256: string };
type Task =
    | ({ kind: 'agent_update' } & AgentUpdate)
    | { kind: 'appliance_scan' | 'appliance_backup' }
    | { kind: 'appliance_download'; version: string }
    | { kind: 'appliance_upgrade'; name: string; from: string; to: string }
    | { kind: 'scan' | 'compose_scan' | 'inventory' }
    | { kind: 'upgrade' | 'compose_update' | 'compose_major' | 'install'; plan: string }
    | { kind: 'preview'; package: string }
    | { kind: 'start_service'; unit: string }
    | { kind: 'deploy' | 'start_stack'; project: string; service?: string | null }
    | { kind: 'maintenance'; name: string; mode: Spec['mode']; packages: Scope | null; docker: Scope | null };
export type Job = { id: string; action: Task };
type Progress = { job: Job; started: number; step: string };
export type Outcome = {
    progress: Progress;
    finished: number;
    result: 'success' | 'error' | 'unknown';
    detail: string;
    changes: Package[];
    removals?: Removal[];
    orphans?: Removal[];
    images?: ImageChange[];
};
export type Activity = { recorded: number; result: Outcome['result'] };
export type Run = { target: string; recorded: number; outcome: Outcome };
type Host = {
    id: string;
    label: string;
    host: string;
    port: number;
    seen: number;
};
export type ApplianceKind =
    | 'opnsense'
    | 'home_assistant'
    | 'truenas'
    | 'unraid'
    | 'unraid_ssh'
    | 'dsm'
    | 'dsm_https'
    | 'pfsense'
    | 'openwrt';
export type Component = {
    id: string;
    name: string;
    installed: string;
    latest: string | null;
    status:
        | 'unknown'
        | 'current'
        | 'download'
        | 'downloading'
        | 'ready'
        | 'pending'
        | 'blocked'
        | 'manual'
        | 'advisory';
    reboot: boolean;
    major: boolean;
    train: string | null;
    image?: { target: string; profile: string; filesystem: string; revision: string };
    changes: { name: string; old: string; new: string; repository: string; reason: string }[];
};
export type Appliance = Host & {
    backup_at: number | null;
    report: {
        kind: ApplianceKind;
        plan: string | null;
        inventory: { components: Component[] };
        running: Progress | null;
        last: Outcome | null;
    };
};
export type System = Target | Appliance;
export type Target = Host & {
    pin: string;
    online: boolean;
    queued: Job | null;
    notice: string | null;
    agent_update: AgentUpdate | null;
    report: {
        hostname: string;
        os: string;
        arch: string;
        version: string;
        self_update: boolean;
        compose_supported: boolean;
        reboot_required: boolean;
        inventory: {
            checked: number;
            packages: string[] | null;
            services: { unit: string; active: boolean }[] | null;
        } | null;
        state: {
            plan: Plan | null;
            install: { package: string; plan: Plan } | null;
            compose: { checked: number; projects: Stack[] } | null;
            running: Progress | null;
            pending_ack: boolean;
            last: Outcome | null;
        };
    };
};
export type Fleet = {
    central: { version: string; pin: string; arch: string; installer: string; binary: string };
    automation: Automation;
    revision: string;
    config_revision: string;
    targets: Target[];
    appliances: Appliance[];
};
export type Tab = 'pakete' | 'docker' | 'dienste' | 'laeufe' | 'agent' | 'updates' | 'sicherung' | 'zugang';
