import { useForm } from '@inertiajs/react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { devices, jobTitle, name, time } from '@/fleet';
import { translateMessage } from '@/messages';
import type { Appliance, Component, Tab } from '@/types/fleet';
import { Actions, Dialog, ErrorMessage } from './Controls';
import { EditAccess } from './Enrollment';
import { Icon } from './Icon';
import { address, Elapsed, RemoveSystem } from './Operations';

type Props = { device: Appliance };

function DeviceAction({ device, action }: Props & { action: 'scan' | 'backup' }) {
    const { t } = useTranslation();
    const form = useForm({ action });
    return (
        <form
            className="inline-job"
            onSubmit={(event) => {
                event.preventDefault();
                form.post(`/appliances/${device.id}/auftraege`, { preserveScroll: true });
            }}
        >
            <button type="submit" className="primary" disabled={!!device.report.running || form.processing}>
                <Icon icon={action === 'scan' ? 'scan' : 'shield'} />
                {action === 'scan' ? t('device.scan') : t('device.capture')}
            </button>
            <ErrorMessage>{form.errors.action}</ErrorMessage>
        </form>
    );
}

function Version({ from, to }: { from: string; to: string | null }) {
    return (
        <div className="versions">
            <code>{from}</code>
            {to && to !== from && (
                <>
                    <Icon icon="arrow" size={14} />
                    <code>{to}</code>
                </>
            )}
        </div>
    );
}

function FirmwareChanges({ item }: { item: Component }) {
    const { t } = useTranslation();
    if (!item.changes.length) return null;
    return (
        <details>
            <summary>{t('common.changes', { count: item.changes.length })}</summary>
            <div className="changes review" tabIndex={0}>
                {item.changes.map((change) => (
                    <div key={change.name}>
                        <b>
                            {change.name} <small>{change.repository}</small>
                        </b>
                        <span>{change.reason}</span>
                        <Version from={change.old} to={change.new} />
                    </div>
                ))}
            </div>
        </details>
    );
}

function BackupPassword({ onChange }: { onChange: (value: string) => void }) {
    const { t } = useTranslation();
    const [password, setPassword] = useState('');
    const [repeat, setRepeat] = useState('');
    const valid = (value: string) =>
        Array.from(value).length >= 12 &&
        new TextEncoder().encode(value).length <= 128 &&
        value.trim() === value &&
        !/\p{Cc}/u.test(value);
    function update(first: string, second: string) {
        setPassword(first);
        setRepeat(second);
        onChange(first === second && valid(first) ? first : '');
    }

    return (
        <>
            <p>{t('device.haBackup')}</p>
            <label>
                {t('device.password')}
                <input
                    required
                    type="password"
                    autoComplete="new-password"
                    minLength={12}
                    maxLength={128}
                    value={password}
                    onChange={(e) => update(e.target.value, repeat)}
                />
            </label>
            <label>
                {t('login.repeat')}
                <input
                    required
                    type="password"
                    autoComplete="new-password"
                    minLength={12}
                    maxLength={128}
                    value={repeat}
                    onChange={(e) => update(password, e.target.value)}
                />
            </label>
            <ErrorMessage>
                {repeat &&
                    (password !== repeat ? t('messages.mismatch') : !valid(password) && t('device.passwordHelp'))}
            </ErrorMessage>
        </>
    );
}

function HomeBackup({ device, close }: Props & { close: () => void }) {
    const { t } = useTranslation();
    const form = useForm({ action: 'backup', backup_password: '' });
    const blocked = !!device.report.running || form.processing || !form.data.backup_password;
    return (
        <Dialog title={t('device.fullBackup')} close={close}>
            <form
                autoComplete="off"
                onSubmit={(event) => {
                    event.preventDefault();
                    if (!blocked)
                        form.post(`/appliances/${device.id}/auftraege`, { preserveScroll: true, onSuccess: close });
                }}
            >
                <p>
                    <b>{name(device)}</b> · <code>{address(device)}</code>
                </p>
                <BackupPassword onChange={(value) => form.setData('backup_password', value)} />
                <ErrorMessage>{form.errors.action}</ErrorMessage>
                <Actions label={t('device.createBackup')} cancel={close} disabled={blocked} />
            </form>
        </Dialog>
    );
}

type Offer = { plan: string; item: Component };

function Download({ device, plan, item }: Props & Offer) {
    const { t } = useTranslation();
    const form = useForm({ action: 'download', plan, version: item.latest });
    return (
        <form
            className="inline-job"
            onSubmit={(event) => {
                event.preventDefault();
                form.post(`/appliances/${device.id}/auftraege`, { preserveScroll: true });
            }}
        >
            <button type="submit" className="small" disabled={!!device.report.running || form.processing}>
                <Icon icon="download" size={15} />
                {t('device.stage')}
            </button>
            <ErrorMessage>{form.errors.action}</ErrorMessage>
        </form>
    );
}

function Confirm({ device, offer: { plan, item }, close }: Props & { offer: Offer; close: () => void }) {
    const { t } = useTranslation();
    const { kind } = device.report;
    const ha = kind === 'home_assistant';
    const impact = item.id === 'core' || item.id === 'os' || item.id === 'supervisor' ? item.id : 'app';
    const latest =
        kind === 'opnsense' || kind === 'pfsense' || (ha && (item.id === 'supervisor' || item.id.startsWith('app:')));
    const externalBackup = kind === 'unraid_ssh' || kind === 'dsm_https';
    const stale = device.report.plan !== plan;
    const form = useForm({
        action: 'upgrade',
        plan,
        component: item.id,
        version: item.latest,
        confirmed: false,
        reboot: item.reboot,
        major: item.major,
        allow_latest: false,
        backup_confirmed: false,
        allow_staged: false,
        staged_version: kind === 'dsm_https' ? '' : null,
        backup_password: ha ? '' : null,
    });
    const blocked =
        stale ||
        !!device.report.running ||
        form.processing ||
        (ha && !form.data.backup_password) ||
        (externalBackup && !form.data.backup_confirmed) ||
        (kind === 'dsm_https' && (!form.data.allow_staged || form.data.staged_version !== item.latest)) ||
        !form.data.confirmed ||
        (latest && !form.data.allow_latest);
    return (
        <Dialog title={t('apt.approve')} close={close}>
            <form
                autoComplete="off"
                onSubmit={(event) => {
                    event.preventDefault();
                    if (!blocked)
                        form.post(`/appliances/${device.id}/auftraege`, { preserveScroll: true, onSuccess: close });
                }}
            >
                <p>
                    <b>{name(device)}</b> · <code>{address(device)}</code>
                </p>
                <div className="between">
                    <strong>{item.name}</strong>
                    <Version from={item.installed} to={item.latest} />
                </div>
                {item.train && <p>{t('device.train', { train: item.train })}</p>}
                <FirmwareChanges item={item} />
                {item.major && <p className="notice warn">{t('device.major')}</p>}
                {kind === 'opnsense' && <p>{t('device.firewall')}</p>}
                {kind === 'pfsense' && <p className="notice warn">{t('device.pfsense')}</p>}
                {item.image && (
                    <>
                        <code>
                            {item.image.target} · {item.image.profile} · {item.image.filesystem} · {item.image.revision}
                        </code>
                        <p className="notice warn">{t('device.flash')}</p>
                    </>
                )}
                {kind === 'truenas' && <p>{t('device.storage')}</p>}
                {kind === 'dsm_https' && (
                    <>
                        <p>{t('device.stagedCheck')}</p>
                        <label>
                            {t('device.stagedVersion')}
                            <input
                                type="text"
                                required
                                maxLength={80}
                                spellCheck={false}
                                value={form.data.staged_version ?? ''}
                                onChange={(e) => form.setData('staged_version', e.target.value)}
                            />
                        </label>
                        <ErrorMessage>
                            {form.data.staged_version &&
                                form.data.staged_version !== item.latest &&
                                t('device.stagedMismatch')}
                        </ErrorMessage>
                        <label className="toolbar">
                            <input
                                type="checkbox"
                                required
                                checked={form.data.allow_staged}
                                onChange={(e) => form.setData('allow_staged', e.target.checked)}
                            />
                            {t('device.allowStaged')}
                        </label>
                    </>
                )}
                {externalBackup && (
                    <>
                        <p className="notice warn">{t(`deviceImpact.${kind}`)}</p>
                        <label className="toolbar">
                            <input
                                type="checkbox"
                                required
                                checked={form.data.backup_confirmed}
                                onChange={(e) => form.setData('backup_confirmed', e.target.checked)}
                            />
                            {kind === 'unraid_ssh' ? t('device.unraidBackup') : t('device.dsmBackup')}
                        </label>
                    </>
                )}
                {ha && (
                    <>
                        <p className="notice warn">{t(`deviceImpact.${impact}`)}</p>
                        <BackupPassword onChange={(value) => form.setData('backup_password', value)} />
                    </>
                )}
                {latest && (
                    <label className="toolbar">
                        <input
                            type="checkbox"
                            required
                            checked={form.data.allow_latest}
                            onChange={(e) => form.setData('allow_latest', e.target.checked)}
                        />
                        {t('device.latest')}
                    </label>
                )}
                <label className="toolbar">
                    <input
                        type="checkbox"
                        required
                        checked={form.data.confirmed}
                        onChange={(e) => form.setData('confirmed', e.target.checked)}
                    />
                    {item.reboot ? t('device.allowReboot') : t('device.allowInterruption')}
                </label>
                <ErrorMessage>{stale ? t('tasks.stale') : form.errors.action}</ErrorMessage>
                <Actions label={t('apt.start')} cancel={close} disabled={blocked} danger={item.major || item.reboot} />
            </form>
        </Dialog>
    );
}

function Updates({ device }: Props) {
    const { t } = useTranslation();
    const { plan, kind, inventory, running } = device.report;
    const [offer, setOffer] = useState<Offer | null>(null);
    return (
        <>
            <div className="between">
                <div>
                    <h2>{t('device.updates')}</h2>
                    <small>{t('common.asOf', { time: time(device.seen) })}</small>
                </div>
                <DeviceAction device={device} action="scan" />
            </div>
            <p>{t(`deviceGuide.${kind}`)}</p>
            {!running &&
                !plan &&
                inventory.components.some((c) => ['ready', 'download', 'downloading'].includes(c.status)) && (
                    <p className="notice">{t('device.rescan')}</p>
                )}
            <div className="device-components">
                {inventory.components.map((item) => (
                    <div key={item.id}>
                        <div className="between">
                            <div>
                                <b>{item.name}</b>
                                <Version from={item.installed} to={item.latest} />
                            </div>
                            <div className="toolbar flex-wrap">
                                <span
                                    className={
                                        item.status === 'current'
                                            ? 'good'
                                            : ['blocked', 'pending', 'manual', 'advisory'].includes(item.status)
                                              ? 'warn'
                                              : ''
                                    }
                                >
                                    {kind === 'dsm_https' && item.status === 'ready'
                                        ? t('device.staged')
                                        : t(`deviceStatus.${item.status}`)}
                                </span>
                                {item.status === 'download' && plan && (
                                    <Download key={plan} device={device} plan={plan} item={item} />
                                )}
                                {item.status === 'ready' && plan && (
                                    <button
                                        className="small"
                                        disabled={!!running}
                                        onClick={() => setOffer({ plan, item })}
                                        aria-label={t('device.review', { name: item.name })}
                                    >
                                        <Icon icon="download" size={15} />
                                        {item.major ? t('device.switch') : t('apt.update')}
                                    </button>
                                )}
                            </div>
                        </div>
                        {item.train && <small>{t('device.train', { train: item.train })}</small>}
                        <FirmwareChanges item={item} />
                    </div>
                ))}
            </div>
            {offer && <Confirm device={device} offer={offer} close={() => setOffer(null)} />}
        </>
    );
}

export function AppliancePanel({ device, tab, revision }: Props & { tab: Tab; revision: string }) {
    const { t } = useTranslation();
    const { running, last, kind } = device.report;
    const [backup, setBackup] = useState(false);
    return (
        <>
            {running ? (
                <section className="transmission moving" aria-label={t('tasks.status')}>
                    <div className="between">
                        <strong className="toolbar">
                            <Icon icon="pulse" />
                            {jobTitle(running.job)}
                        </strong>
                        <Elapsed started={running.started} />
                    </div>
                    <div role="status" className="step">
                        {translateMessage(t, running.step)}
                    </div>
                </section>
            ) : last && last.result !== 'success' ? (
                <p className="notice err">{t(`tasks.${last.result}`, { detail: translateMessage(t, last.detail) })}</p>
            ) : (
                last &&
                last.progress.job.action.kind !== 'appliance_scan' &&
                tab !== 'laeufe' && (
                    <p className="notice good">
                        {translateMessage(t, last.detail)} · {time(last.finished)}
                    </p>
                )
            )}
            {tab === 'updates' && <Updates device={device} />}
            {tab === 'sicherung' && kind === 'home_assistant' && (
                <>
                    <div className="between">
                        <h2>{t('device.fullBackup')}</h2>
                        <button className="primary" type="button" disabled={!!running} onClick={() => setBackup(true)}>
                            <Icon icon="shield" />
                            {t('device.createBackup')}
                        </button>
                    </div>
                    <p>{t('device.haLocation')}</p>
                    {device.backup_at && <p>{t('device.lastBackup', { time: time(device.backup_at) })}</p>}
                    {backup && <HomeBackup device={device} close={() => setBackup(false)} />}
                </>
            )}
            {tab === 'sicherung' && kind !== 'home_assistant' && (
                <>
                    <div className="between">
                        <h2>{t('device.config', { name: devices[kind].name })}</h2>
                        <DeviceAction device={device} action="backup" />
                    </div>
                    <p>{t('device.backupInfo')}</p>
                    {device.backup_at && (
                        <div className="between">
                            <span>{t('common.asOf', { time: time(device.backup_at) })}</span>
                            <a className="button" href={`/api/appliances/${device.id}/backup`} download>
                                <Icon icon="download" />
                                {t('device.download', { format: kind === 'openwrt' ? 'tar.gz' : 'XML' })}
                            </a>
                        </div>
                    )}
                </>
            )}
            {tab === 'zugang' && (
                <>
                    <dl className="facts">
                        <dt>{t('device.type')}</dt>
                        <dd>{devices[kind].name}</dd>
                        <dt>{t('agent.address')}</dt>
                        <dd>
                            <code>{address(device)}</code>
                        </dd>
                        <dt>{t('agent.connection')}</dt>
                        <dd>{devices[kind].protocol}</dd>
                        <dt>{t('agent.lastSeen')}</dt>
                        <dd>{time(device.seen)}</dd>
                    </dl>
                    <p>{t('device.credentials')}</p>
                    <div className="between">
                        <EditAccess device={device} revision={revision} />
                        <RemoveSystem target={device} />
                    </div>
                </>
            )}
        </>
    );
}
