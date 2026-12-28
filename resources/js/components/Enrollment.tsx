import { useForm } from '@inertiajs/react';
import { useState } from 'react';
import { Trans, useTranslation } from 'react-i18next';
import type { Fleet } from '@/types/fleet';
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

export function Enrollment({ central, label }: { central: Fleet['central']; label?: string }) {
    const { t } = useTranslation();
    const [step, setStep] = useState(0);
    const form = useForm({ host: '', port: '9443', label: '', pin: '' });
    function close() {
        setStep(0);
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
                                form.transform((data) => ({ ...data, port: Number(data.port), pin: data.pin.trim() }));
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
                </Dialog>
            )}
        </>
    );
}
