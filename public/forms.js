import { address, brand, escape, icon, name, notice, packageList, packages, stamp } from './ui.js';
import { imageChanges, services } from './compose.js';

const error = '<p class="form-error" role="alert"></p>';

export function credentials(setup) {
    const title = setup ? 'Zentrale einrichten' : 'Anmelden';
    const field = (label, id) => `<label for="${id}">${label}</label>
        <div class="password-field">
            <input id="${id}" name="${id}" type="password" required autocomplete="${setup ? 'new-password' : 'current-password'}" ${setup ? 'minlength="12" aria-describedby="policy"' : ''}>
            <button type="button" class="plain" data-action="reveal" aria-label="${label} anzeigen" aria-controls="${id}">${icon('eye')}</button>
        </div>`;
    return `<section class="auth">
        <div class="auth-box">
            <div class="diagram"><img src="/network.svg" alt="" width="520" height="370"></div>
            <form id="${setup ? 'setup' : 'login'}">
                ${brand}
                <h1>${title}</h1>
                <p>${setup ? 'Lege das Passwort für dein lokales Administratorkonto fest.' : 'Melde dich mit dem Passwort der Zentrale an.'}</p>
                <input type="hidden" name="username" value="admin" autocomplete="username">
                ${field('Passwort', 'password')}
                ${setup ? `<p id="policy">Mindestens 12 Zeichen, höchstens 72 Byte.</p>${field('Passwort wiederholen', 'again')}` : ''}
                ${error}
                <button class="primary" type="submit">${setup ? 'Konto einrichten' : 'Anmelden'} ${icon('next')}</button>
            </form>
        </div>
    </section>`;
}

export function frame(title, body) {
    return `<div class="dialog-head"><h2 id="dialog-title" tabindex="-1">${title}</h2>
        <button type="button" class="plain" aria-label="Schließen" data-action="close">${icon('close', 22)}</button></div>${body}`;
}

export function footer(label, action = 'close', danger = false) {
    return `${error}<div class="dialog-foot">
        <button type="button" data-action="${action}">${action === 'close' ? 'Abbrechen' : 'Zurück'}</button>
        <button type="submit" class="${danger ? 'destructive' : 'primary'}">${label}</button>
    </div>`;
}

function steps(second) {
    return `<ol class="steps"><li ${second ? '' : 'aria-current="step"'}>1. Installieren</li>
        <li ${second ? 'aria-current="step"' : ''}>2. Verbinden</li></ol>`;
}

export function install(central, local) {
    // Both fingerprints and hashes come from the authenticated overview.
    // Never run an unverified downloaded script as root.
    const verify = `printf '%s  install.sh\\n' '${central.installer}' | sha256sum -c -`;
    const args = `--central ${central.pin} --sha256 ${central.binary}`;
    const origin = location.origin;
    const command = local
        ? `${verify} &&\nsh install.sh --source ./updater-agent ${args}`
        : `(\n  set -e\n  dir=$(mktemp -d)\n  trap 'rm -rf "$dir"' EXIT\n  cd "$dir"\n  curl -fsS '${origin}/download/install.sh' -o install.sh\n  ${verify}\n  sh install.sh --source '${origin}/download/updater-agent' ${args}\n)`;
    return frame('System hinzufügen', `
        ${steps(false)}
        <p>Für Debian 12 oder 13 mit systemd, <code>libssl.so.3</code> und <code>${escape(central.arch)}</code>. Gib TCP-Port <code>9443</code> nur für die Zentrale frei.</p>
        <div class="switch" role="group" aria-label="Installationsart">
            <button data-action="url" aria-pressed="${!local}">Per Download</button>
            <button data-action="local" aria-pressed="${local}">Lokale Dateien</button>
        </div>
        ${local ? `<p>Kopiere beide Dateien in ein eigenes Verzeichnis auf dem Gast. Führe dort den Befehl als root aus.</p>
            <div class="files"><a href="/download/install.sh" download="install.sh">${icon('download')} install.sh</a>
            <a href="/download/updater-agent" download="updater-agent">${icon('download')} updater-agent</a></div>`
            : `<p>Der Gast braucht <code>curl</code> und Zugriff auf <code>${escape(origin)}</code>. Führe den Befehl auf dem Gast als root aus.</p>
            ${loopback() ? notice('Die Zentrale ist über eine lokale Adresse geöffnet. Ohne Tunnel nutze „Lokale Dateien“.', 'info') : ''}`}
        <div class="command"><pre id="command" tabindex="0">${escape(command)}</pre>
            <button class="plain" data-action="copy">${icon('copy', 16)} Befehl kopieren</button></div>
        <p>Das Skript zeigt den Fingerabdruck des Agenten an. Du brauchst ihn im nächsten Schritt.</p>
        <div class="dialog-foot"><button data-action="next" class="primary">Weiter ${icon('next')}</button></div>`);
}

export function loopback() {
    return ['localhost', '127.0.0.1', '[::1]'].includes(location.hostname);
}

export function enrollment() {
    return frame('System hinzufügen', `${steps(true)}
        <form id="enroll">
            <p>Die Zentrale öffnet die Verbindung zum Agenten. Verwende eine Adresse, die sie erreichen kann.</p>
            <div class="endpoint">
                <label>IP-Adresse oder DNS-Name<input name="host" required maxlength="253" placeholder="debian.lan" autocomplete="off" spellcheck="false"></label>
                <label>Port<input type="number" name="port" inputmode="numeric" min="1" max="65535" value="9443" required></label>
            </div>
            <label>Anzeigename <span>(optional)</span><input name="label" maxlength="64" placeholder="Hostname des Gasts" autocomplete="off"></label>
            <label>Fingerabdruck des Agenten<textarea name="pin" rows="2" required spellcheck="false" autocomplete="off" placeholder="SHA-256 aus der Installation"></textarea></label>
            <p>Auf dem Gast erneut anzeigen: <code>updater-agent identity</code> als root.</p>
            ${footer('Verbinden', 'previous')}
        </form>`);
}

export function confirmUpdate(t) {
    const {plan} = t.report.state;
    const items = plan.packages.updates;
    return frame('Update freigeben', `<form id="upgrade" data-id="${t.id}" data-plan="${plan.id}">
        <p><b>${name(t)}</b> · <code>${address(t)}</code><br>Geprüft: ${stamp(plan.checked)}</p>
        <div class="review" tabindex="0">${packageList(items)}</div>
        ${footer(`${packages(items.length)} installieren`)}
    </form>`);
}

export function confirmCompose(t, id) {
    const plan = t.report.state.compose;
    const update = plan.projects.flatMap(p => p.updates).find(u => u.id === id);
    const {major, changes} = update;
    const title = major ? 'Major-Update freigeben' : 'Docker-Update freigeben';
    const edits = changes.some(c => c.source);
    return frame(title, `<form class="compose-approval" id="${major ? 'compose_major' : 'compose_update'}" data-id="${t.id}" data-plan="${id}">
        <div class="proposal" tabindex="0" role="region" aria-label="Geplante Änderungen">
            <p><b>${name(t)} · ${escape(changes[0].project)}</b><br>${services(changes.length)} · Geprüft: ${stamp(plan.checked)}</p>
            ${edits ? '<p>Der Agent passt die angegebenen Dateien auf dem Gast an.</p>' : ''}
            ${imageChanges(changes)}
        </div>
        ${footer(major ? 'Major-Update starten' : 'Update starten', 'close', major)}
    </form>`);
}

export function deploy(t) {
    return frame('Neuer Stack', `<form id="deploy" data-id="${t.id}" autocomplete="off">
        <p>${name(t)} · Docker Compose</p>
        <label>Stack-Name<input name="project" placeholder="intranet" required pattern="[a-z0-9][a-z0-9_\\-]*" maxlength="63" spellcheck="false" title="Kleinbuchstaben, Zahlen, Bindestrich und Unterstrich. Mit Buchstabe oder Zahl beginnen."></label>
        <label>compose.yaml<textarea name="compose" rows="11" spellcheck="false" required placeholder="services:&#10;  web:&#10;    image: nginx:stable-alpine"></textarea></label>
        <label>.env <span>(optional)</span><textarea name="env" rows="3" spellcheck="false" placeholder="VERSION=1.0.0"></textarea></label>
        ${footer('Stack starten')}
    </form>`);
}

export function addPackage(t) {
    return frame('Paket installieren', `<form id="preview" data-id="${t.id}" autocomplete="off">
        <p>APT · ${name(t)}</p>
        <label>Paketname<input type="search" name="package" id="package" placeholder="z. B. htop" required minlength="2" maxlength="255" spellcheck="false" autocapitalize="off"></label>
        <div id="suggestions" aria-live="polite"></div>
        ${footer('Installation prüfen')}
    </form>`);
}

export function installation(t) {
    const {package: pkg, plan} = t.report.state.install;
    return frame('Installation prüfen', `<form id="install" data-id="${t.id}" data-plan="${plan.id}">
        <p><b>${name(t)} · ${escape(pkg)}</b> · ${stamp(plan.checked)}</p>
        <div class="review" tabindex="0">${packageList(plan.packages.updates)}</div>
        ${footer('Jetzt installieren')}
    </form>`);
}

export function confirmRemoval(t) {
    return frame('System entfernen?', `<form id="remove" data-id="${t.id}">
        <p><b>${name(t)}</b> · <code>${address(t)}</code></p>
        <p>Die Zentrale löscht die Verbindung und den Verlauf dieses Systems. Der Agent bleibt installiert. Bereits gestartete Aufträge laufen weiter.</p>
        ${footer('System entfernen', 'close', true)}
    </form>`);
}
