import { useForm } from '@inertiajs/react';
import { useState } from 'react';
import { Trans, useTranslation } from 'react-i18next';
import { configHeaders, devices } from '@/fleet';
import type { Appliance, ApplianceKind, Fleet } from '@/types/fleet';
import { Actions, Dialog, ErrorMessage } from './Controls';
import { Icon } from './Icon';

function Installer({ central, next }: { central: Fleet['central']; next: () => void }) {
    const { t } = useTranslation();
    const loopback = ['localhost', '127.0.0.1', '[::1]'].includes(location.hostname);
    const [local, setLocal] = useState(loopback);
    const [copy, setCopy] = useState('');
    const verify = `printf '%s  install.sh\\n' '${central.installer}' | sha256sum -c -`;
    const run = `sh install.sh --from ${local ? '.' : `'${location.origin}/download'`} --central ${central.pin}`;
    const command = local
        ? `${verify} &&\n${run}`
        : `(\n  set -e\n  dir=$(mktemp -d)\n  trap 'rm -rf "$dir"' EXIT\n  cd "$dir"\n  curl -fsS '${location.origin}/download/install.sh' -o install.sh\n  ${verify}\n  ${run}\n)`;
    async function copyCommand() {
        try {
            await navigator.clipboard.writeText(command);
            setCopy(t('enroll.copied'));
        } catch {
            setCopy(t('enroll.manualCopy'));
        }
    }

    return (
        <>
            <p>
                <Trans i18nKey="enroll.install" components={{ code: <code /> }} />
            </p>
            <details>
                <summary>{t('enroll.supported')}</summary>
                <ul className="list-disc ps-5">
                    <li>Debian 12/13</li>
                    <li>Ubuntu 22.04/24.04/26.04/26.10</li>
                    <li>Proxmox VE 8/9</li>
                    <li>Proxmox Backup Server 3/4</li>
                    <li>OpenMediaVault 7/8</li>
                    <li>Raspberry Pi OS 12/13</li>
                </ul>
                <p>
                    <Trans i18nKey="enroll.requirements" components={{ code: <code /> }} />
                </p>
            </details>
            <div className="segments" role="group" aria-label={t('enroll.method')}>
                <button
                    aria-pressed={!local}
                    onClick={() => {
                        setLocal(false);
                        setCopy('');
                    }}
                >
                    {t('enroll.download')}
                </button>
                <button
                    aria-pressed={local}
                    onClick={() => {
                        setLocal(true);
                        setCopy('');
                    }}
                >
                    {t('enroll.local')}
                </button>
            </div>
            {local ? (
                <>
                    <p>
                        <Trans i18nKey="enroll.files" components={{ code: <code /> }} />
                    </p>
                    <div className="toolbar flex-wrap">
                        {['install.sh', 'amd64', 'arm64', 'armhf'].map((file) => (
                            <a
                                className="button small"
                                key={file}
                                href={`/download/${file === 'install.sh' ? file : `updater-agent-${file}`}`}
                                download
                            >
                                <Icon icon="download" size={14} />
                                {file}
                            </a>
                        ))}
                    </div>
                </>
            ) : (
                <p>
                    <Trans
                        i18nKey="enroll.remote"
                        values={{ origin: location.origin }}
                        components={{ code: <code /> }}
                    />
                    {loopback && ` ${t('enroll.loopback')}`}
                </p>
            )}
            <div className="command">
                <pre tabIndex={0}>{command}</pre>
                <button className="plain small" onClick={() => void copyCommand()}>
                    <Icon icon="copy" /> <span role="status">{copy || t('enroll.copy')}</span>
                </button>
            </div>
            <p>{t('enroll.keepFingerprint')}</p>
            <div className="actions">
                <button className="primary" onClick={next}>
                    {t('common.next')} <Icon icon="arrow" />
                </button>
            </div>
        </>
    );
}

type AccessEdit = { device: Appliance; revision: string };

export function EditAccess({ device, revision }: AccessEdit) {
    const { t } = useTranslation();
    const [open, setOpen] = useState(false);
    const close = () => setOpen(false);
    return (
        <>
            <button disabled={!!device.report.running} onClick={() => setOpen(true)}>
                <Icon icon="edit" />
                {t('device.edit')}
            </button>
            {open && (
                <Dialog title={t('device.edit')} close={close}>
                    <DeviceForm kind={device.report.kind} edit={{ device, revision }} close={close} />
                </Dialog>
            )}
        </>
    );
}

function DeviceForm({ kind: initial, close, edit }: { kind: ApplianceKind; close: () => void; edit?: AccessEdit }) {
    const { t } = useTranslation();
    const [verified, setVerified] = useState(false);
    const [revision] = useState(edit?.revision);
    const stale = edit?.revision !== revision;
    const busy = !!edit?.device.report.running;
    const form = useForm({
        kind: initial,
        label: edit?.device.label ?? '',
        host: edit?.device.host ?? '',
        port: String(edit?.device.port ?? devices[initial].port),
        pin: '',
        username: initial === 'unraid_ssh' ? 'root' : '',
        secret: '',
        privacy: '',
    });
    const { kind } = form.data;
    const ssh = devices[kind].protocol === 'SSH';
    const modes: ApplianceKind[] =
        initial === 'unraid' || initial === 'unraid_ssh'
            ? ['unraid_ssh', 'unraid']
            : initial === 'dsm' || initial === 'dsm_https'
              ? ['dsm_https', 'dsm']
              : [];
    return (
        <form
            autoComplete="off"
            onSubmit={(event) => {
                event.preventDefault();
                if (stale || busy || form.processing || (edit && ssh && !verified)) return;
                form.transform(({ label, port, ...data }) => ({
                    label,
                    access: { ...data, port: Number(port) },
                    ...(edit && ssh ? { confirm_host_key: verified } : {}),
                }));
                if (edit && revision) {
                    form.put(`/appliances/${edit.device.id}`, {
                        headers: configHeaders(revision),
                        preserveScroll: true,
                        onSuccess: close,
                    });
                } else {
                    form.post('/appliances', { onSuccess: close });
                }
            }}
        >
            {edit && <p>{t('device.replace')}</p>}
            {modes.length > 0 && (
                <label>
                    {t('device.access')}
                    <select
                        disabled={form.processing}
                        value={kind}
                        onChange={(e) => {
                            const next = e.target.value as ApplianceKind;
                            const port = edit && next === initial ? edit.device.port : devices[next].port;
                            setVerified(false);
                            form.clearErrors();
                            form.setData({
                                label: form.data.label,
                                host: form.data.host,
                                kind: next,
                                port: String(port),
                                pin: '',
                                username: next === 'unraid_ssh' ? 'root' : '',
                                secret: '',
                                privacy: '',
                            });
                        }}
                    >
                        {modes.map((mode) => (
                            <option key={mode} value={mode}>
                                {devices[mode].protocol} ·{' '}
                                {mode === 'dsm' || mode === 'unraid' ? t('device.readOnly') : t('device.install')}
                            </option>
                        ))}
                    </select>
                </label>
            )}
            <p>{t(`deviceSetup.${kind}`)}</p>
            <div className="grid grid-cols-[minmax(0,1fr)_6rem] gap-3">
                <label>
                    {t('enroll.host')}
                    <input
                        required
                        readOnly={!!edit}
                        maxLength={253}
                        spellCheck={false}
                        placeholder={`${kind.replace(/_(ssh|https)$/, '').replace('_', '')}.lan`}
                        value={form.data.host}
                        onChange={(e) => form.setData('host', e.target.value)}
                    />
                </label>
                <label>
                    {t('enroll.port')}
                    <input
                        required
                        readOnly={!!edit && kind === initial}
                        type="number"
                        inputMode="numeric"
                        min={1}
                        max={65535}
                        value={form.data.port}
                        onChange={(e) => form.setData('port', e.target.value)}
                    />
                </label>
            </div>
            <label>
                {t('enroll.displayName')} <span>{t('common.optional')}</span>
                <input
                    maxLength={64}
                    placeholder={form.data.host || devices[kind].name}
                    value={form.data.label}
                    onChange={(e) => form.setData('label', e.target.value)}
                />
            </label>
            {kind !== 'home_assistant' && kind !== 'unraid' && (
                <label>
                    {kind === 'opnsense' ? t('device.key') : t('device.user')}
                    <input
                        required
                        maxLength={ssh || kind === 'dsm' ? 32 : 256}
                        spellCheck={false}
                        type={kind === 'opnsense' ? 'password' : 'text'}
                        autoComplete="off"
                        value={form.data.username}
                        onChange={(e) => form.setData('username', e.target.value)}
                    />
                </label>
            )}
            {ssh ? (
                <label>
                    {t('device.privateKey')}
                    <textarea
                        required
                        rows={4}
                        maxLength={16384}
                        spellCheck={false}
                        autoComplete="off"
                        placeholder="-----BEGIN OPENSSH PRIVATE KEY-----"
                        value={form.data.secret}
                        onChange={(e) => form.setData('secret', e.target.value)}
                    />
                </label>
            ) : (
                <label>
                    {kind === 'opnsense'
                        ? t('device.secret')
                        : kind === 'dsm_https'
                          ? t('device.dsmPassword')
                          : kind === 'dsm'
                            ? t('device.auth')
                            : kind === 'home_assistant'
                              ? t('device.token')
                              : t('device.key')}
                    <input
                        type="password"
                        autoComplete="new-password"
                        required
                        minLength={kind === 'dsm' ? 8 : 1}
                        maxLength={kind === 'dsm' ? 128 : 8192}
                        value={form.data.secret}
                        onChange={(e) => form.setData('secret', e.target.value)}
                    />
                </label>
            )}
            {kind === 'dsm' ? (
                <label>
                    {t('device.privacy')}
                    <input
                        type="password"
                        autoComplete="new-password"
                        required
                        minLength={8}
                        maxLength={128}
                        value={form.data.privacy}
                        onChange={(e) => form.setData('privacy', e.target.value)}
                    />
                </label>
            ) : (
                <label>
                    {ssh ? t('device.hostKey') : t('device.cert')}
                    {!ssh && <span> {t('common.optional')}</span>}
                    <textarea
                        rows={2}
                        required={ssh}
                        spellCheck={false}
                        placeholder={ssh ? 'ssh-ed25519 AAAA…' : 'SHA-256'}
                        value={form.data.pin}
                        onChange={(e) => {
                            setVerified(false);
                            form.setData('pin', e.target.value);
                        }}
                    />
                    <small className="block mt-1">{ssh ? t('device.ssh') : t('device.tls')}</small>
                </label>
            )}
            <p>{t('device.credentials')}</p>
            {edit && ssh && (
                <label className="toolbar">
                    <input
                        type="checkbox"
                        required
                        checked={verified}
                        onChange={(e) => setVerified(e.target.checked)}
                    />
                    {t('device.verifyHostKey')}
                </label>
            )}
            <ErrorMessage>
                {stale ? t('editor.stale') : busy ? t('messages.inProgress') : form.errors.host}
            </ErrorMessage>
            <Actions
                cancel={close}
                disabled={form.processing || stale || busy}
                label={form.processing ? t('enroll.connecting') : edit ? t('device.save') : t('enroll.connect')}
            />
        </form>
    );
}

export function Enrollment({ central, label }: { central: Fleet['central']; label?: string }) {
    const { t } = useTranslation();
    const [step, setStep] = useState(0);
    const [kind, setKind] = useState<ApplianceKind | 'agent'>('agent');
    const form = useForm({ host: '', port: '9443', label: '', pin: '' });
    function close() {
        setStep(0);
        setKind('agent');
        form.resetAndClearErrors();
    }
    return (
        <>
            <button className="primary" onClick={() => setStep(1)}>
                <Icon icon="plus" />
                {label ?? t('enroll.add')}
            </button>
            {step > 0 && (
                <Dialog title={t('enroll.add')} close={close}>
                    <label>
                        {t('device.type')}
                        <select
                            value={kind}
                            onChange={(e) => {
                                setStep(1);
                                setKind(e.target.value as ApplianceKind | 'agent');
                            }}
                        >
                            <option value="agent">{t('device.agent')}</option>
                            <optgroup label={t('device.direct')}>
                                {Object.entries(devices)
                                    .filter(([id]) => id !== 'unraid' && id !== 'dsm')
                                    .map(([id, device]) => (
                                        <option key={id} value={id}>
                                            {device.name}
                                            {id !== 'unraid_ssh' && id !== 'dsm_https' && ` · ${device.protocol}`}
                                        </option>
                                    ))}
                            </optgroup>
                        </select>
                    </label>
                    {kind !== 'agent' ? (
                        <DeviceForm key={kind} kind={kind} close={close} />
                    ) : (
                        <>
                            <div className="steps">
                                <button aria-current={step === 1 ? 'step' : undefined} onClick={() => setStep(1)}>
                                    01 {t('enroll.installation')}
                                </button>
                                <Icon icon="next" size={15} />
                                <button aria-current={step === 2 ? 'step' : undefined} onClick={() => setStep(2)}>
                                    02 {t('agent.connection')}
                                </button>
                            </div>
                            {step === 1 ? (
                                <Installer central={central} next={() => setStep(2)} />
                            ) : (
                                <form
                                    onSubmit={(event) => {
                                        event.preventDefault();
                                        form.transform((data) => ({
                                            ...data,
                                            port: Number(data.port),
                                            pin: data.pin.trim(),
                                        }));
                                        form.post('/systeme', { onSuccess: close });
                                    }}
                                >
                                    <p>{t('enroll.address')}</p>
                                    <div className="grid grid-cols-[1fr_6rem] gap-3">
                                        <label>
                                            {t('enroll.host')}
                                            <input
                                                required
                                                maxLength={253}
                                                autoComplete="off"
                                                spellCheck={false}
                                                placeholder="debian.lan"
                                                value={form.data.host}
                                                onChange={(e) => form.setData('host', e.target.value)}
                                            />
                                        </label>
                                        <label>
                                            {t('enroll.port')}
                                            <input
                                                type="number"
                                                inputMode="numeric"
                                                min={1}
                                                max={65535}
                                                required
                                                value={form.data.port}
                                                onChange={(e) => form.setData('port', e.target.value)}
                                            />
                                        </label>
                                    </div>
                                    <label>
                                        {t('enroll.displayName')} <span>{t('common.optional')}</span>
                                        <input
                                            maxLength={64}
                                            placeholder={t('enroll.hostname')}
                                            value={form.data.label}
                                            onChange={(e) => form.setData('label', e.target.value)}
                                        />
                                    </label>
                                    <label>
                                        {t('enroll.fingerprint')}
                                        <textarea
                                            required
                                            rows={2}
                                            spellCheck={false}
                                            placeholder={t('enroll.sha')}
                                            value={form.data.pin}
                                            onChange={(e) => form.setData('pin', e.target.value)}
                                        />
                                    </label>
                                    <p>
                                        <Trans i18nKey="enroll.identity" components={{ code: <code /> }} />
                                    </p>
                                    <ErrorMessage>{form.errors.host}</ErrorMessage>
                                    <Actions
                                        cancel={() => setStep(1)}
                                        back
                                        disabled={form.processing}
                                        label={form.processing ? t('enroll.connecting') : t('enroll.connect')}
                                    />
                                </form>
                            )}
                        </>
                    )}
                </Dialog>
            )}
        </>
    );
}
