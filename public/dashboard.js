import { address, brand, busy, escape, icon, name, notice, packageList, packages, removalList, stamp, updates } from './ui.js';
import { composeView, dockerUpdates, imageChanges } from './compose.js';
import { planner } from './planner.js';

export function shell() {
    return `<header><div class="wrap topbar">
        <a href="#/" aria-label="Updater – Übersicht">${brand}</a>
        <nav aria-label="Hauptmenü">
            <a href="#/" id="nav-home">${icon('grid')} Übersicht</a>
            <a href="#/jobs" id="nav-jobs">${icon('calendar')} Jobs</a>
            <a href="#/verlauf" id="nav-history">${icon('history')} Verlauf</a>
        </nav>
        <div class="toolbar">
            <button type="button" class="plain" id="live" data-action="live"></button>
            <button type="button" class="plain" data-action="settings" aria-label="Einstellungen" title="Einstellungen">${icon('settings', 20)}</button>
            <button type="button" class="plain" data-action="logout" aria-label="Abmelden" title="Abmelden">${icon('logout')}<span>Abmelden</span></button>
        </div>
    </div></header>
    <div class="wrap content"><div id="connection" role="alert"></div><div id="view"></div></div>`;
}

function activity(runs) {
    const now = new Date();
    const days = new Map();
    for (let i = 13; i >= 0; i--) {
        const day = new Date(now.getFullYear(), now.getMonth(), now.getDate() - i);
        days.set(day.toDateString(), {label: day.toLocaleDateString('de-DE'), ok: 0, failed: 0});
    }
    let ok = 0, failed = 0;
    for (const {recorded, outcome} of runs) {
        const day = days.get(new Date(recorded * 1000).toDateString());
        if (!day) continue;
        if (outcome.result === 'success') { day.ok++; ok++; }
        else { day.failed++; failed++; }
    }
    const max = Math.max(1, ...Array.from(days.values(), d => d.ok + d.failed));
    const bars = Array.from(days.values(), (d, i) => {
        const h = 55 * d.ok / max;
        const f = 55 * d.failed / max;
        return `<g transform="translate(${i * 10} 0)">
            <title>${d.label}: ${d.ok} erfolgreich, ${d.failed} mit Problemen</title>
            <rect width="6" height="55" y="1" rx="2" fill="var(--track)"/>
            <rect width="6" height="${h}" y="${56 - h}" rx="1" fill="var(--blue)"/>
            <rect width="6" height="${f}" y="${56 - h - f}" rx="1" fill="var(--red)"/>
        </g>`;
    }).join('');
    return `<div class="stat activity">
        <div><h2>Aktivität · 14 Tage</h2><strong>${ok + failed}</strong>
        <p>${ok} erfolgreich · ${failed} mit Problemen</p></div>
        <svg role="img" aria-label="Läufe pro Tag, letzter Balken heute" viewBox="0 0 136 57">${bars}</svg>
    </div>`;
}

function metrics({targets, runs}) {
    const online = targets.filter(t => t.online).length;
    const open = targets.flatMap(updates);
    const security = open.filter(p => p.security).length;
    const missing = targets.filter(t => !t.report.state.plan).length;
    const affected = targets.filter(t => updates(t).length).length;
    const distribution = (symbol, label, count) => {
        const value = missing === targets.length ? '–' : count;
        return `<div title="${label}: ${value}">${icon(symbol, 17)}<span class="sr">${label}: </span>
            <svg viewBox="0 0 84 8" aria-hidden="true">
                <rect width="84" height="8" rx="3" fill="var(--track)"/>
                <rect width="${84 * count / Math.max(open.length, 1)}" height="8" rx="3" fill="currentColor"/>
            </svg>${value}</div>`;
    };
    return `<section class="metrics panel" aria-label="Kennzahlen">
        <div class="stat">
            <div><h2>Erreichbarkeit</h2><strong>${online}<span> / ${targets.length}</span></strong>
            <p>${online} online · ${targets.length - online} offline</p></div>
            <svg class="ring" viewBox="0 0 80 80" aria-hidden="true">
                <circle cx="40" cy="40" r="31" stroke="var(--track)" stroke-width="6" fill="none"/>
                <circle cx="40" cy="40" r="31" stroke="var(--accent)" stroke-width="6" fill="none"
                    pathLength="100" stroke-dasharray="${online * 100 / targets.length} 100" transform="rotate(-90 40 40)"/>
                <circle cx="40" cy="40" r="39" stroke="var(--line)" stroke-dasharray="1 3" fill="none"/>
                <path d="M22 40h9l5-11 7 22 5-11h10" stroke="var(--accent)" stroke-width="2" stroke-linejoin="round" fill="none"/>
            </svg>
        </div>
        <div class="stat">
            <div><h2>APT-Updates</h2><strong>${missing === targets.length ? '–' : open.length}</strong>
            <p>${missing ? `${missing} ungeprüft` : affected ? `Auf ${affected} ${affected === 1 ? 'System' : 'Systemen'}` : 'Letzter Prüfstand'}</p></div>
            <div class="distribution">
                ${distribution('shield', 'Sicherheitsupdates', security)}
                ${distribution('box', 'Andere Pakete', open.length - security)}
            </div>
        </div>
        ${activity(runs)}
    </section>`;
}

function targetList({targets, search}, active, tab) {
    return `<aside class="systems panel" aria-label="Zielsysteme">
        <h2>Zielsysteme <span class="count">${targets.length}</span></h2>
        <label class="search-field">${icon('search')}<input id="search" type="search" value="${escape(search)}" aria-label="System suchen" placeholder="Name oder Adresse"></label>
        <div class="list">${targets.map(t => {
            const apt = updates(t).length, docker = dockerUpdates(t);
            const count = apt + docker;
            const {plan, compose, last} = t.report.state;
            const label = [
                apt && `${apt} APT-Update${apt === 1 ? '' : 's'}`,
                docker && `${docker} Docker-Dienst${docker === 1 ? '' : 'e'} mit Updates`,
            ].filter(Boolean).join(' · ');
            const attention = t.report.reboot_required || !plan || plan.packages.removals?.length || plan.packages.held.length ||
                plan.packages.kept.length || (last && last.result !== 'success') ||
                compose?.projects.some(p => p.services.some(s => s.note));
            const text = `${t.label} ${t.report.hostname} ${t.host}`.toLocaleLowerCase();
            return `<a class="target" href="#/system/${t.id}${['docker', 'dienste'].includes(tab) ? '/' + tab : ''}" data-search="${escape(text)}" ${t === active ? 'aria-current="true"' : ''}>
                <span class="machine ${t.online ? 'online' : ''}">${icon('server', 20)}<i></i></span>
                <span class="target-name"><b>${name(t)}</b><code>${escape(t.host)}</code></span>
                <span class="sr">${t.online ? 'Online' : 'Offline'}</span>
                ${t.online && busy(t) ? `<span class="spinning" aria-label="Beschäftigt">${icon('scan')}</span>` :
                    count ? `<span class="count pending" title="${label}"><span aria-hidden="true">${count}</span><span class="sr">${label}</span></span>` :
                    attention ? `${icon('warning')}<span class="sr">Hinweis prüfen</span>` :
                    `${icon('check')}<span class="sr">Keine Updates im geprüften Bestand</span>`}
            </a>`;
        }).join('')}</div>
        <p id="no-results" hidden>Kein System gefunden.</p>
    </aside>`;
}

function status(t) {
    const {running, last, pending_ack} = t.report.state;
    const text = running?.step ?? (pending_ack ? 'Ergebnis bestätigen' : 'Auftrag senden');
    let content = t.notice ? notice(t.notice, 'info') : '';
    if (!t.online) content += notice(`Letzter Kontakt: ${new Date(t.seen * 1000).toLocaleString('de-DE')}. Angezeigt wird der letzte bekannte Stand.`, 'info');
    if (busy(t)) {
        content += t.online
            ? `<div class="progress"><span class="spinning">${icon('scan')}</span>${escape(text)} …</div>`
            : notice('Auftrag nicht bestätigt. Der Agent meldet den Stand nach der Wiederverbindung.');
    } else if (last && last.result !== 'success') {
        content += notice(`${last.result === 'unknown' ? 'Ausgang unklar' : 'Letzter Lauf fehlgeschlagen'}: ${last.detail}`);
    }
    if (t.report.reboot_required) content += notice('Neustart erforderlich. Starte den Gast bei Gelegenheit manuell neu.');
    return content;
}

function packageView(t, disabled, blocked) {
    const {plan, last, install} = t.report.state;
    if (!plan) return busy(t) || last?.result === 'error' ? '' : '<p class="empty">Keine aktuelle Paketprüfung. Wähle „Neu prüfen“.</p>';
    const {updates: items, held, kept, method, removals} = plan.packages;
    const strategy = method === 'full_upgrade' ? ' · full-upgrade' : '';
    const excluded = [
        ['Gehalten', held], ['Von APT zurückgestellt', kept],
    ].filter(([, entries]) => entries.length).map(([label, entries]) =>
        `<p class="excluded"><b>${label}:</b> ${entries.map(escape).join(', ')}</p>`).join('');
    return `${install ? `<div class="prepared"><span><code>${escape(install.package)}</code> · Installation vorbereitet</span>
        <button data-action="installation" ${disabled}>Ansehen ${icon('next', 16)}</button></div>` : ''}
        <div class="checked"><strong>${packages(items.length)} aktualisierbar${strategy}</strong><span>Geprüft: ${stamp(plan.checked)}</span></div>
        ${blocked ? notice('Update gestoppt: Paketentfernungen sind in den Einstellungen deaktiviert.') : ''}
        ${removalList(removals, method === 'autoremove' ? 'Verwaiste Abhängigkeiten' : 'Für das Update entfernen')}
        ${excluded}
        ${items.length ? packageList(items) : removals?.length ? '' : `<div class="empty">
            ${excluded ? `<span class="clear caution">${icon('warning', 24)}</span>
                <h3>Pakete ausgenommen</h3>
                <p>${kept.length ? 'Prüfe die zurückgestellten Pakete auf dem Gast.' : 'Der Agent ändert keine gehaltenen Pakete.'}</p>` :
                `<span class="clear">${icon('check', 26)}</span>
                <h3>Keine offenen Updates</h3>
                <p>Stand der letzten Paketprüfung</p>`}</div>`}`;
}

function serviceView(t, disabled, search) {
    if (!t.report.inventory) return notice('Aktualisiere den Agenten über „System hinzufügen“.', 'info');
    const {services, checked} = t.report.inventory;
    if (!services) return '<p>Dienste nicht verfügbar. Lies den Bestand erneut ein.</p>';
    return `<div class="checked"><strong>${services.filter(s => s.active).length} von ${services.length} aktiv</strong>
        <span>Stand: ${stamp(checked)}</span></div>
        <label class="search-field">${icon('search')}<input type="search" id="service-search" value="${escape(search)}" aria-label="Dienst suchen" placeholder="systemd-Dienst suchen"></label>
        <div class="units">${services.map(s => `<div data-unit="${escape(s.unit)}">
            <code>${escape(s.unit)}</code>
            ${s.active ? '<span class="state online">Aktiv</span>' :
                `<button data-action="start_service" data-plan="${escape(s.unit)}" ${disabled}>${icon('play', 15)} Starten<span class="sr"> · ${escape(s.unit)}</span></button>`}
        </div>`).join('')}<p class="empty" id="no-services" hidden>Kein Dienst gefunden.</p></div>`;
}

function connectionView(t) {
    const rows = [
        ['Hostname', escape(t.report.hostname)], ['Adresse', address(t)], ['Agent', `v${escape(t.report.version)} · ${escape(t.report.arch)}`],
        ['Verbindung', 'WSS · gegenseitige TLS-Authentifizierung'], ['Fingerabdruck (SHA-256)', `<code>${escape(t.pin)}</code>`],
    ];
    return `<dl class="facts">${rows.map(([k, v]) => `<dt>${k}</dt><dd>${v}</dd>`).join('')}</dl>
        <button class="plain danger" data-action="remove" ${busy(t) && t.online ? 'disabled' : ''}>${icon('trash')} System entfernen</button>`;
}

function targetDetail(t, {runs, serviceSearch, automation}, view) {
    const count = updates(t).length;
    const removals = t.report.state.plan?.packages.removals?.length;
    const blocked = removals && !automation.apt.allow_removals && !busy(t);
    const disabled = busy(t) || !t.online ? 'disabled' : '';
    const docker = dockerUpdates(t);
    const tabs = [['pakete', 'Pakete'], ['docker', 'Docker'], ['dienste', 'Dienste'], ['laeufe', 'Läufe'], ['agent', 'Agent']];
    const path = `#/system/${t.id}`;
    return `<section class="detail panel" aria-label="Systemdetails">
        <div class="detail-bar">
            <div class="identity"><div><h2>${name(t)}</h2><span class="state ${t.online ? 'online' : ''}">${t.online ? 'Online' : 'Offline'}</span></div>
                <p>${escape(t.report.os)} <span>·</span> <code>${escape(t.report.arch)}</code></p></div>
            ${view === 'pakete' ? `<div class="actions">
                <button data-action="scan" ${disabled}>${icon('scan')} Neu prüfen</button>
                ${t.report.inventory ? `<button data-action="preview" ${disabled}>${icon('plus')} Paket installieren</button>` : ''}
                ${count || removals ? `<button class="primary" data-action="upgrade" ${blocked ? 'disabled' : disabled}>${icon('update')} Aktualisieren</button>` : ''}
            </div>` : view === 'docker' && t.report.compose_supported ? `<div class="actions">
                <button data-action="compose_scan" ${disabled}>${icon('scan')} Docker prüfen</button>
                ${t.report.inventory ? `<button data-action="deploy" ${disabled}>${icon('plus')} Neuer Stack</button>` : ''}
            </div>` : view === 'dienste' && t.report.inventory ? `<div class="actions">
                <button data-action="inventory" ${disabled}>${icon('scan')} Bestand aktualisieren</button>
            </div>` : ''}
        </div>
        ${status(t)}
        <nav class="tabs" aria-label="Systemdetails">${tabs.map(([key, title]) =>
            `<a href="${path}/${key}" ${key === view ? 'aria-current="page"' : ''}>${title}${key === 'docker' && docker ? `<span class="count pending">${docker}<span class="sr"> mit Updates</span></span>` : ''}</a>`).join('')}</nav>
        ${view === 'docker' ? composeView(t, disabled) : view === 'agent' ? connectionView(t) : view === 'laeufe'
            ? runList(runs.filter(r => r.target === t.id), [t]) : view === 'dienste' ? serviceView(t, disabled, serviceSearch) : packageView(t, disabled, blocked)}
    </section>`;
}

const results = {success: 'Erfolgreich', error: 'Fehler', unknown: 'Unklar'};
const actions = {scan: 'Paketprüfung', upgrade: 'Paketupdate', compose_scan: 'Docker-Prüfung',
    compose_update: 'Docker-Update', compose_major: 'Docker-Major-Update', preview: 'Installation prüfen',
    inventory: 'Bestand', install: 'Paketinstallation', start_service: 'Dienst starten', start_stack: 'Container starten', deploy: 'Neuer Stack'};

function actionName(action, images) {
    if (action.kind === 'maintenance') return `${escape(action.name)} · ${action.mode === 'check' ? 'Prüfung' : 'Update'}`;
    const item = action.unit ?? action.project ?? action.package ?? images[0]?.project;
    return `${actions[action.kind]}${item ? ` · ${escape(item)}` : ''}`;
}

function runList(runs, targets, all = false) {
    if (!runs.length) return `<div class="empty">${icon('history', 28)}<h3>Noch keine Läufe</h3><p>Hier erscheinen abgeschlossene Prüfungen und Updates.</p></div>`;
    const byId = new Map(targets.map(t => [t.id, t]));
    return `<div class="runs">${runs.map(({target, outcome}) => {
        const t = byId.get(target);
        const {progress, finished, changes, images = [], result, detail} = outcome;
        const seconds = Math.max(0, finished - progress.started);
        return `<details data-job="${progress.job.id}">
            <summary><span class="result ${result}">${icon(result === 'success' ? 'check' : 'warning', 16)}${results[result]}</span>
                <b>${all && t ? `${name(t)} · ` : ''}${actionName(progress.job.action, images)}</b>
                <span class="duration">${seconds ? `${seconds} s` : '&lt; 1 s'}</span>${stamp(finished)}${icon('chevron', 16)}
            </summary>
            <div class="run-body"><p>${escape(detail)}</p>
                ${removalList(outcome.removals, 'Beim Update entfernt')}${removalList(outcome.orphans, 'Verwaiste Abhängigkeiten entfernt')}
                ${changes.length ? packageList(changes) : ''}${imageChanges(images, progress.job.action.kind === 'maintenance')}</div>
        </details>`;
    }).join('')}</div>`;
}

export function route(targets) {
    const [, page, id, tab] = location.hash.split('/');
    const chosen = targets.find(t => t.id === id);
    return {
        section: page === 'verlauf' ? 'history' : page === 'jobs' ? 'jobs' : 'home',
        detail: page === 'system' && !!chosen,
        target: chosen ?? targets[0],
        tab: ['docker', 'dienste', 'laeufe', 'agent'].includes(tab) ? tab : 'pakete',
    };
}

export function dashboard(data) {
    const {targets, runs, filter} = data;
    const {section, detail, target, tab} = route(targets);
    if (section === 'jobs') return planner(data);
    if (section === 'history') {
        return `<div class="heading"><h1 tabindex="-1">Verlauf</h1>
            <select id="filter" aria-label="Verlauf nach Zielsystem filtern">
                <option value="">Alle Systeme</option>
                ${targets.map(t => `<option value="${t.id}" ${t.id === filter ? 'selected' : ''}>${name(t)}</option>`).join('')}
            </select></div>
            <section class="panel run-history"><h2>Letzte 30 Tage</h2>
                ${runList(filter ? runs.filter(r => r.target === filter) : runs, targets, true)}
            </section>`;
    }
    if (!target) {
        return `<section class="onboarding panel">
            <img src="/network.svg" alt="" width="520" height="370">
            <div><h1 tabindex="-1">Erstes System verbinden</h1>
            <p>Installiere den Agenten auf Debian, Ubuntu, Proxmox VE oder Raspberry Pi OS. Er prüft die Pakete direkt nach dem Start. Du entscheidest, wann er Updates installiert.</p>
            <button class="primary" data-action="add">${icon('plus')} System hinzufügen</button></div>
        </section>`;
    }
    return `<div class="${detail ? 'selected' : 'overview'}">
        <div class="heading"><h1 tabindex="-1">Systemübersicht</h1>
            <button data-action="add">${icon('plus')} System hinzufügen</button>
        </div>
        ${metrics(data)}
        <a href="#/" class="mobile-back">${icon('back')} Alle Zielsysteme</a>
        <div class="workspace">${targetList(data, target, tab)}${targetDetail(target, data, tab)}</div>
    </div>`;
}
