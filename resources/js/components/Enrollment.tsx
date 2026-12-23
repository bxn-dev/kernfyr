import { useForm } from '@inertiajs/react';
import { useState } from 'react';
import type { Fleet } from '@/types/fleet';
import { Actions, Dialog, ErrorMessage } from './Controls';
import { Icon } from './Icon';

function Installer({ central, next }: { central: Fleet['central']; next: () => void }) {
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
            setCopy('Kopiert');
        } catch {
            setCopy('Markiere und kopiere den Befehl direkt.');
        }
    }

    return (
        <>
            <p>
                Installiere den Agenten als root auf dem Gast. Gib TCP-Port <code>9443</code> nur für die Zentrale frei.
            </p>
            <details>
                <summary>Unterstützte Systeme</summary>
                <p>
                    Debian 12/13, Ubuntu 22.04/24.04/26.04/26.10, Proxmox VE 8/9 und Raspberry Pi OS 12/13 mit systemd
                    und <code>libssl.so.3</code> (Ubuntu 26.10: <code>libssl3t64</code>).
                </p>
            </details>
            <div className="segments" role="group" aria-label="Installationsart">
                <button
                    aria-pressed={!local}
                    onClick={() => {
                        setLocal(false);
                        setCopy('');
                    }}
                >
                    Per Download
                </button>
                <button
                    aria-pressed={local}
                    onClick={() => {
                        setLocal(true);
                        setCopy('');
                    }}
                >
                    Lokale Dateien
                </button>
            </div>
            {local ? (
                <>
                    <p>
                        Kopiere <code>install.sh</code> und den passenden Agenten in ein Verzeichnis. Die Architektur
                        zeigt <code>dpkg --print-architecture</code>.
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
                    Das Skript lädt den passenden Agenten (amd64, arm64, armhf) mit <code>curl</code> von{' '}
                    <code>{location.origin}</code>.
                    {loopback && ' Diese Adresse ist nur lokal erreichbar. Nutze ohne Tunnel „Lokale Dateien“.'}
                </p>
            )}
            <div className="command">
                <pre tabIndex={0}>{command}</pre>
                <button className="plain small" onClick={() => void copyCommand()}>
                    <Icon icon="copy" /> <span role="status">{copy || 'Befehl kopieren'}</span>
                </button>
            </div>
            <p>Den ausgegebenen Fingerabdruck des Agenten brauchst du im nächsten Schritt.</p>
            <div className="actions">
                <button className="primary" onClick={next}>
                    Weiter <Icon icon="arrow" />
                </button>
            </div>
        </>
    );
}

export function Enrollment({ central, label = 'System hinzufügen' }: { central: Fleet['central']; label?: string }) {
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
                {label}
            </button>
            {step > 0 && (
                <Dialog title="System hinzufügen" close={close}>
                    <div className="steps">
                        <button aria-current={step === 1 ? 'step' : undefined} onClick={() => setStep(1)}>
                            01 Installation
                        </button>
                        <Icon icon="next" size={15} />
                        <button aria-current={step === 2 ? 'step' : undefined} onClick={() => setStep(2)}>
                            02 Verbindung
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
                            <p>Gib die Adresse an, unter der die Zentrale den Agenten erreicht.</p>
                            <div className="grid grid-cols-[1fr_6rem] gap-3">
                                <label>
                                    IP-Adresse oder DNS-Name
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
                                    Port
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
                                Anzeigename <span>(optional)</span>
                                <input
                                    maxLength={64}
                                    placeholder="Hostname des Gasts"
                                    value={form.data.label}
                                    onChange={(e) => form.setData('label', e.target.value)}
                                />
                            </label>
                            <label>
                                Fingerabdruck des Agenten
                                <textarea
                                    required
                                    rows={2}
                                    spellCheck={false}
                                    placeholder="SHA-256 aus der Installation"
                                    value={form.data.pin}
                                    onChange={(e) => form.setData('pin', e.target.value)}
                                />
                            </label>
                            <p>
                                Auf dem Gast erneut anzeigen: <code>updater-agent identity</code> als root.
                            </p>
                            <ErrorMessage>{form.errors.host}</ErrorMessage>
                            <Actions
                                cancel={() => setStep(1)}
                                back
                                disabled={form.processing}
                                label={form.processing ? 'Verbinde …' : 'Verbinden'}
                            />
                        </form>
                    )}
                </Dialog>
            )}
        </>
    );
}
