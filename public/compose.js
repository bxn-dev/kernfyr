import { busy, escape, icon, notice, stamp } from './ui.js';

export const services = n => `${n} ${n === 1 ? 'Dienst' : 'Dienste'}`;
const short = digest => escape(digest.replace(/^sha256:/, '').slice(0, 12));
const tag = image => escape(image.slice(image.lastIndexOf(':') + 1));

export function dockerUpdates(t) {
    const projects = t.report.state.compose?.projects ?? [];
    // A service may have both a regular and a major version available.
    return projects.reduce((total, p) => total + new Set(
        p.updates.flatMap(u => u.changes.map(c => c.service))
    ).size, 0);
}

function destination(change) {
    return change.from === change.to
        ? `<code title="${escape(change.digest)}">${short(change.digest)}</code>`
        : `<code>${tag(change.to)}</code>`;
}

export function imageChanges(changes, showProject = false) {
    return changes.map(c => `<div class="image-change">
        <b>${showProject ? `${escape(c.project)}/` : ''}${escape(c.service)}</b><span>${escape(c.source ?? 'Tag bleibt gleich')}</span>
        <code title="${escape(c.previous)}">${escape(c.from)} · ${short(c.previous)}</code>
        <code title="${escape(c.digest)}">${icon('next', 15)}<span>${escape(c.to)} · ${short(c.digest)}</span></code>
    </div>`).join('');
}

function projectView(p, disabled, canStart) {
    const start = service => `<button data-action="start_stack" data-plan="${escape(p.name)}" data-service="${escape(service ?? '')}" ${disabled}>
        ${icon('play', 15)} ${service ? 'Starten' : 'Stack starten'}<span class="sr"> · ${escape(p.name)}${service ? `/${escape(service)}` : ''}</span></button>`;
    const regular = p.updates.find(u => !u.major);
    const majors = p.updates.filter(u => u.major);
    const rows = p.services.map(s => {
        const change = regular?.changes.find(c => c.service === s.name);
        const running = `${s.running} von ${s.replicas} ${s.replicas === 1 ? 'Container' : 'Containern'} ${s.running === 1 ? 'läuft' : 'laufen'}`;
        return `<div class="service">
            <div class="service-name">
                <b>${escape(s.name)}</b>
                <span class="replicas ${s.running === s.replicas ? 'online' : ''}" title="${running}">
                    <span aria-hidden="true">${s.running}/${s.replicas}</span><span class="sr">${running}</span>
                </span>
            </div>
            <div class="image-ref">
                <code title="${escape(s.digest)}">${escape(s.image)}${change && !change.source ? ` · ${short(s.digest)}` : ''}</code>
                ${change ? `<span class="destination">${icon('next', 15)}<span class="sr">Ziel:</span>${destination(change)}</span>` : ''}
            </div>
            ${canStart && s.running < s.replicas ? start(s.name) : ''}
            ${s.note ? `<p>${icon('warning', 15)}${escape(s.note)}</p>` : ''}
        </div>`;
    }).join('');
    return `<section class="project">
        <div class="project-head">
            <h3>${icon('nodes', 17)}${escape(p.name)}</h3>
            ${canStart && p.services.some(s => s.running < s.replicas) ? start() : ''}
            ${regular ? `<button class="primary" data-action="compose_update" data-plan="${regular.id}" ${disabled}>
                ${services(regular.changes.length)} aktualisieren<span class="sr"> in ${escape(p.name)}</span></button>` : ''}
        </div>
        ${rows}
        ${majors.map(u => `<div class="major">
            <span>${icon('warning', 16)}${u.changes.map(c => escape(c.service)).join(', ')}</span>
            <button data-action="compose_major" data-plan="${u.id}" ${disabled}>
                Major ${destination(u.changes[0])} prüfen<span class="sr"> für ${u.changes.map(c => escape(c.service)).join(', ')} in ${escape(p.name)}</span>
            </button>
        </div>`).join('')}
    </section>`;
}

export function composeView(t, disabled) {
    if (!t.report.compose_supported) {
        return notice('Dieser Agent unterstützt Docker noch nicht. Führe die Installation unter „System hinzufügen“ auf dem Gast erneut aus. Die Verbindung bleibt erhalten.', 'info');
    }
    const plan = t.report.state.compose;
    if (!plan) {
        if (busy(t)) return '';
        return `<div class="empty compose-empty">${icon('nodes', 30)}
            <h3>Compose-Projekte erkennen</h3>
            <p>Wähle „Docker prüfen“. Der Agent liest die Container der lokalen Docker Engine und sucht in den Registries nach neuen Images. Du brauchst keine Ordner anzugeben.</p>
        </div>`;
    }
    const {projects, checked} = plan;
    const all = projects.flatMap(p => p.services);
    const notes = all.filter(s => s.note).length;
    const skipped = all.filter(s => s.skipped).length;
    const running = all.reduce((n, s) => n + s.running, 0);
    const priority = p => p.updates.some(u => !u.major) ? 0 : p.updates.length ? 1 : 2;
    return `<div class="checked">
        <strong>${projects.length} ${projects.length === 1 ? 'Projekt' : 'Projekte'} · ${services(all.length)}</strong>
        <span>Stand: ${stamp(checked)}</span>
    </div>
    ${projects.length ? `<div class="docker-stats">
        ${skipped < all.length ? `<span>${icon('update', 16)} ${dockerUpdates(t)} mit Updates</span>` : ''}
        ${skipped ? `<span>${icon('box', 16)} ${skipped} ohne Versionsprüfung</span>` : ''}
        <span>${icon('pulse', 16)} ${running} Container ${running === 1 ? 'läuft' : 'laufen'}</span>
        ${notes ? `<span>${icon('warning', 16)} ${notes} ${notes === 1 ? 'Hinweis' : 'Hinweise'}</span>` : ''}
    </div>
    ${[...projects].sort((a, b) => priority(a) - priority(b)).map(p => projectView(p, disabled, !!t.report.inventory)).join('')}` :
    `<div class="empty compose-empty">${icon('nodes', 30)}<h3>Keine Compose-Projekte gefunden</h3>
        <p>Der Agent erkennt laufende und gestoppte Compose-Container. Einzelne Container und Projekte ohne Container erscheinen hier nicht.</p></div>`}`;
}
