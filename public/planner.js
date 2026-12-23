import { address, escape, icon, name, stamp } from './ui.js';
import { footer, frame } from './forms.js';

const days = ['Mo', 'Di', 'Mi', 'Do', 'Fr', 'Sa', 'So'];
const localZone = Intl.DateTimeFormat().resolvedOptions().timeZone ?? 'UTC';
const states = {
    waiting: 'Wartet', sent: 'Gestartet', success: 'Erfolgreich', error: 'Fehler',
    unknown: 'Unklar', missed: 'Verpasst', blocked: 'Angehalten', unsupported: 'Agent zu alt',
};
const checked = on => on ? 'checked' : '';
const option = (key, title, current) => `<option value="${key}" ${key === current ? 'selected' : ''}>${escape(title)}</option>`;
const sortedGroups = data => Object.entries(data.automation.groups).sort(([, a], [, b]) => a.name.localeCompare(b.name, 'de'));

export function settings({automation}) {
    const {apt} = automation;
    return frame('Einstellungen', `<form id="settings">
        <fieldset><legend>APT · Systemupdates</legend>
            <label class="opt-in"><input type="checkbox" name="allow_removals" role="switch" aria-describedby="removal-hint" ${checked(apt.allow_removals)}>
                Nötige Paketentfernungen erlauben</label>
            <p id="removal-hint">Proxmox VE und Raspberry Pi OS nutzen <code>full-upgrade</code>. Ohne diese Erlaubnis stoppt das Update, wenn APT Pakete entfernen müsste.</p>
        </fieldset>
        <fieldset><legend>Nach jedem APT-Update</legend>
            <label class="opt-in"><input type="checkbox" name="autoremove" role="switch" aria-describedby="cleanup-hint" ${checked(apt.autoremove)}>
                Verwaiste Abhängigkeiten entfernen</label>
            <label class="opt-in"><input type="checkbox" name="autoclean" role="switch" aria-describedby="cleanup-hint" ${checked(apt.autoclean)}>
                Veraltete Downloads aus dem APT-Cache löschen</label>
            <p id="cleanup-hint">Die Bereinigung gilt für das ganze System, auch bei einer Paketauswahl und nach fehlgeschlagenen Updates. Reine Prüfungen ändern nichts.</p>
        </fieldset>
        <fieldset><legend>Docker · Wartungsjobs</legend>
            <label class="opt-in"><input type="checkbox" name="allow_major" role="switch" aria-describedby="major-hint" ${checked(automation.allow_major)}>
                Major-Updates automatisch installieren</label>
            <p id="major-hint">Andernfalls gibst du neue Hauptversionen einzeln frei.</p>
        </fieldset>
        ${footer('Speichern')}
    </form>`);
}

function groupRow(id, label, members) {
    return `<div class="group-row">
        <div><h3>${escape(label)} <span class="count">${members.length}</span></h3>
            <p>${id ? members.map(name).join(', ') || 'Keine Systeme' : 'Alle aktuellen und künftigen Systeme'}</p></div>
        ${id ? `<button class="plain" data-action="group" data-plan="${id}" aria-label="Gruppe ${escape(label)} bearbeiten" title="Gruppe bearbeiten">${icon('edit')}</button>` : ''}
    </div>`;
}

function scopeSummary(selection, title) {
    if (!selection) return '';
    const text = selection.kind === 'all' ? 'Alle' :
        `${selection.kind === 'except' ? 'Alle außer ' : ''}${selection.names.map(escape).join(', ')}`;
    return `<p><b>${title}:</b> ${text}</p>`;
}

function timing({spec: {schedule}, next, paused}) {
    if (!schedule) return 'Manuell';
    const {time, days: selected, zone} = schedule;
    const rhythm = selected.length === 7 ? 'Täglich' : selected.map(day => days[day - 1]).join(', ');
    return `${rhythm} · ${escape(time)} <span>${escape(zone)}</span>
        <p>${paused ? 'Pausiert' : next ? `Nächster Start: ${stamp(next)}${zone !== localZone ? ' lokal' : ''}` : 'Kein Start geplant'}</p>`;
}

function lastRun(id, batch, targets) {
    if (!batch) return '';
    const entries = Object.entries(batch.targets);
    const ok = entries.filter(([, s]) => s.state === 'success').length;
    return `<details data-job="${id}" class="batch">
        <summary>${icon('chevron', 16)}${stamp(batch.started)}<span>${ok}/${entries.length} erfolgreich</span></summary>
        ${entries.map(([key, {state}]) => {
            const t = targets.find(t => t.id === key);
            return `<div><a href="#/system/${key}/laeufe">${t ? name(t) : 'Entfernt'}${key === batch.pilot ? ' · Vorabtest' : ''}</a>
                <span class="result ${state}">${states[state]}</span></div>`;
        }).join('')}
    </details>`;
}

function ruleRow([id, rule], {automation, targets}) {
    const {spec, paused, last} = rule;
    const active = Object.values(last?.targets ?? {}).some(s => s.state === 'waiting' || s.state === 'sent');
    const group = automation.groups[spec.group];
    const empty = !(group?.targets ?? targets).length;
    const label = escape(spec.name);
    const pause = paused ? 'Fortsetzen' : 'Pausieren';
    return `<article class="job-row">
        <div class="job-main">
            <div class="job-identity"><h3>${label}</h3>
                <p>${escape(group?.name ?? 'Alle')} · ${spec.mode === 'check' ? 'Nur prüfen' : 'Aktualisieren'}${spec.pilot ? ' · Vorabtest' : ''}</p>
            </div>
            <div class="timing">${timing(rule)}</div>
            <div class="job-tools">
                <button data-action="run" data-plan="${id}" ${active || empty ? 'disabled' : ''}>
                    ${active ? `<span class="spinning">${icon('scan', 16)}</span> Läuft` : `${icon('play', 16)} Starten`}<span class="sr"> · ${label}</span>
                </button>
                ${spec.schedule ? `<button class="plain" data-action="pause" data-plan="${id}" data-paused="${!paused}" title="${pause}" aria-label="${pause} · ${label}">${icon(paused ? 'play' : 'pause')}</button>` : ''}
                <button class="plain" data-action="rule" data-plan="${id}" title="Job bearbeiten" aria-label="Job ${label} bearbeiten" ${active ? 'disabled' : ''}>${icon('edit')}</button>
            </div>
        </div>
        <div class="job-scope">${scopeSummary(spec.packages, 'APT')}${scopeSummary(spec.docker, 'Docker')}</div>
        ${lastRun(id, last, targets)}
    </article>`;
}

export function planner(data) {
    const {automation, targets} = data;
    const rules = Object.entries(automation.rules).sort(([, a], [, b]) =>
        (a.next ?? Infinity) - (b.next ?? Infinity) || a.spec.name.localeCompare(b.spec.name, 'de'));
    return `<div class="heading"><h1 tabindex="-1">Jobs</h1>
        <button data-action="rule">${icon('plus')} Job erstellen</button></div>
        <div class="planner">
            <aside class="panel groups">
                <h2>Gruppen</h2>
                ${groupRow(null, 'Alle', targets)}
                ${sortedGroups(data).map(([id, g]) => groupRow(id, g.name, targets.filter(t => g.targets.includes(t.id)))).join('')}
                <button data-action="group">${icon('plus')} Gruppe erstellen</button>
            </aside>
            <section class="panel jobs">
                <h2>Wartungsjobs <span class="count">${rules.length}</span></h2>
                ${rules.length ? rules.map(entry => ruleRow(entry, data)).join('') : `<div class="empty">
                    ${icon('calendar', 32)}<h3>Noch keine Jobs</h3>
                    <p>Prüfe einzelne Pakete täglich oder aktualisiere eine Gruppe jede Woche.</p>
                </div>`}
            </section>
        </div>`;
}

function editorFooter(type, id) {
    const remove = id ? `<button type="button" class="plain danger" data-action="delete_${type}" data-plan="${id}">${icon('trash', 16)} Löschen</button>` : '';
    return `${remove}${footer('Speichern')}`;
}

export function confirmDelete(data, action, id) {
    const group = action === 'delete_group';
    const title = group ? data.automation.groups[id].name : data.automation.rules[id].spec.name;
    return frame(`${group ? 'Gruppe' : 'Job'} löschen?`, `<form id="${action}" data-id="${id}">
        <p>${escape(title)}</p>${footer('Löschen', 'close', true)}</form>`);
}

export function groupEditor(data, id) {
    const group = data.automation.groups[id];
    return frame(group ? 'Gruppe bearbeiten' : 'Gruppe erstellen', `<form id="group" data-id="${id ?? ''}">
        <label>Gruppenname<input name="title" maxlength="64" required value="${escape(group?.name ?? '')}" placeholder="z. B. Webserver"></label>
        <fieldset><legend>Zielsysteme</legend>
            <div class="choices">${data.targets.map(t => `<label>
                <input type="checkbox" name="targets" value="${t.id}" ${checked(group?.targets.includes(t.id))}>
                ${name(t)}<code>${address(t)}</code></label>`).join('') || '<p>Noch keine Systeme verbunden.</p>'}
            </div>
        </fieldset>
        ${editorFooter('group', id)}
    </form>`);
}

function scopeSelect(key, title, selection) {
    const current = selection?.kind ?? 'off';
    return `<div class="scope" data-key="${key}">
        <label>${title}<select name="${key}">
            ${option('off', 'Nicht einbeziehen', current)}
            ${option('all', key === 'packages' ? 'Alle Pakete · vollständiges Systemupdate' : 'Alle laufenden Dienste', current)}
            ${option('only', 'Nur Auswahl', current)}
            ${option('except', 'Alle außer Auswahl', current)}
        </select></label>
        <div class="picker" hidden>
            <input type="search" aria-label="${title} durchsuchen" placeholder="${key === 'packages' ? 'Installierte Pakete' : 'Stacks oder Stack/Dienst'} durchsuchen" autocomplete="off" spellcheck="false">
            <div class="choices"></div>
            <p class="selection"></p>
        </div>
    </div>`;
}

function scheduleFields(schedule) {
    const rhythm = !schedule ? 'manual' : schedule.days.length === 7 ? 'daily' : 'weekly';
    const zone = schedule?.zone ?? localZone;
    return `<label>Ausführung<select name="rhythm">
        ${option('manual', 'Manuell', rhythm)}${option('daily', 'Täglich', rhythm)}${option('weekly', 'Wöchentlich', rhythm)}
    </select></label>
    <fieldset id="week"><legend>Wochentage</legend>
        <div class="week">${days.map((day, i) => `<label><input type="checkbox" name="days" value="${i + 1}"
            ${checked((rhythm === 'weekly' ? schedule.days : [1]).includes(i + 1))}>${day}</label>`).join('')}</div>
    </fieldset>
    <fieldset id="window"><legend>Wartungsfenster</legend>
        <div class="window">
            <label>Beginn<input type="time" name="time" required value="${escape(schedule?.time ?? '03:00')}"></label>
            <label>Dauer (Min.)<input type="number" min="1" max="720" name="minutes" required value="${schedule?.minutes ?? 60}"></label>
            <label>Zeitzone<input name="zone" required value="${escape(zone)}" placeholder="Europe/Berlin" spellcheck="false"></label>
        </div>
    </fieldset>`;
}

export function ruleEditor(data, id) {
    const spec = data.automation.rules[id]?.spec ?? {mode: 'check', packages: {kind: 'all'}};
    return frame(id ? 'Job bearbeiten' : 'Job erstellen', `<form id="rule" data-id="${id ?? ''}">
        <label>Jobname<input name="title" maxlength="64" required value="${escape(spec.name ?? '')}" placeholder="z. B. Systemupdate am Sonntag"></label>
        <div class="pair">
            <label>Gruppe<select name="group">${option('', 'Alle', spec.group ?? '')}
                ${sortedGroups(data).map(([key, g]) => option(key, g.name, spec.group)).join('')}
            </select></label>
            <label>Aktion<select name="mode">
                ${option('check', 'Nur prüfen', spec.mode)}${option('apply', 'Prüfen und aktualisieren', spec.mode)}
            </select></label>
        </div>
        <label class="pilot"><input type="checkbox" name="pilot" ${checked(spec.pilot)}>Erst auf einem erreichbaren System testen</label>
        ${scopeSelect('packages', 'APT-Pakete', spec.packages)}
        ${data.automation.apt.autoremove ? '<p id="scope-hint" hidden>Nach dem Update entfernt APT verwaiste Abhängigkeiten auf dem ganzen System, auch außerhalb der Auswahl.</p>' : ''}
        ${scopeSelect('docker', 'Docker', spec.docker)}
        ${scheduleFields(spec.schedule)}
        ${editorFooter('rule', id)}
    </form>`);
}

function fillPicker(scope, targets, selected) {
    const docker = scope.dataset.key === 'docker';
    const choices = new Set(selected);
    for (const {report} of targets) {
        if (docker) {
            for (const project of report.state.compose?.projects ?? []) {
                choices.add(project.name);
                for (const service of project.services) choices.add(`${project.name}/${service.name}`);
            }
        } else {
            for (const pkg of report.inventory?.packages ?? []) choices.add(pkg);
        }
    }
    const search = scope.querySelector('input[type=search]');
    search.value = '';
    const list = scope.querySelector('.choices');
    list.innerHTML = [...choices].sort().map(key => `<label>
        <input type="checkbox" name="${scope.dataset.key}_items" value="${escape(key)}" ${checked(selected.has(key))}>
        <code>${escape(key)}</code>${docker && !key.includes('/') ? '<span>Ganzer Stack</span>' : ''}</label>`).join('');
    list.insertAdjacentHTML('beforeend', `<p>${choices.size ? 'Keine Treffer.' : 'Noch kein Bestand in dieser Gruppe.'}</p>`);
    search.oninput = () => {
        const term = search.value.trim().toLowerCase();
        let visible = 0;
        for (const input of list.querySelectorAll('input')) {
            input.parentElement.hidden = !input.value.toLowerCase().includes(term);
            if (!input.parentElement.hidden) visible++;
        }
        list.lastElementChild.hidden = visible > 0;
    };
    list.onchange = () => {
        const values = Array.from(list.querySelectorAll(':checked'), el => el.value);
        scope.querySelector('.selection').textContent = values.length ? `Auswahl: ${values.join(', ')}` : `${choices.size} Einträge · nichts ausgewählt`;
    };
    search.oninput();
    list.onchange();
}

export function setupRule(form, data, id) {
    const fields = form.elements;
    const spec = data.automation.rules[id]?.spec;
    const group = () => {
        fields.pilot.parentElement.hidden = !fields.group.value;
        const members = data.automation.groups[fields.group.value]?.targets;
        return data.targets.filter(t => !members || members.includes(t.id));
    };
    const scopes = form.querySelectorAll('.scope');
    const hint = form.querySelector('#scope-hint');
    const showHint = () => {
        if (hint) hint.hidden = fields.mode.value !== 'apply' || !['only', 'except'].includes(fields.packages.value);
    };
    fields.mode.onchange = showHint;
    const update = (scope, names) => {
        const picker = scope.querySelector('.picker');
        const kind = scope.querySelector('select').value;
        showHint();
        picker.hidden = kind === 'off' || kind === 'all';
        if (!picker.hidden && !picker.dataset.loaded) {
            const selected = names ?? Array.from(picker.querySelectorAll('input:checked'), el => el.value);
            fillPicker(scope, group(), new Set(selected));
            picker.dataset.loaded = 'true';
        }
    };
    group();
    for (const scope of scopes) {
        const key = scope.dataset.key;
        update(scope, spec?.[key]?.names);
        fields[key].onchange = () => update(scope);
    }
    fields.group.onchange = () => {
        group();
        for (const scope of scopes) {
            delete scope.querySelector('.picker').dataset.loaded;
            update(scope);
        }
    };
    fields.rhythm.onchange = () => {
        const rhythm = fields.rhythm.value;
        fields.week.disabled = fields.week.hidden = rhythm !== 'weekly';
        fields.window.disabled = fields.window.hidden = rhythm === 'manual';
    };
    fields.rhythm.onchange();
}

export function automationEdit(form) {
    const values = new FormData(form);
    const edit = {action: form.id, id: form.dataset.id || undefined};
    if (form.id === 'settings') return {...edit, allow_major: values.has('allow_major'), apt: {
        allow_removals: values.has('allow_removals'), autoremove: values.has('autoremove'), autoclean: values.has('autoclean'),
    }};
    if (form.id === 'group') return {...edit, group: {name: values.get('title').trim(), targets: values.getAll('targets')}};
    if (form.id !== 'rule') return edit;
    const scope = key => {
        const kind = values.get(key);
        if (kind === 'off') return null;
        if (kind === 'all') return {kind};
        const names = values.getAll(`${key}_items`);
        if (!names.length) throw new Error(key === 'packages' ? 'Wähle mindestens ein Paket.' : 'Wähle mindestens einen Stack oder Dienst.');
        return {kind, names};
    };
    const group = values.get('group') || null;
    const rhythm = values.get('rhythm');
    const schedule = rhythm === 'manual' ? null : {
        days: rhythm === 'daily' ? [1, 2, 3, 4, 5, 6, 7] : values.getAll('days').map(Number),
        time: values.get('time'), minutes: Number(values.get('minutes')), zone: values.get('zone').trim(),
    };
    if (schedule && !schedule.days.length) throw new Error('Wähle mindestens einen Wochentag.');
    return {...edit, spec: {
        name: values.get('title').trim(), group, pilot: !!group && values.has('pilot'),
        mode: values.get('mode'), packages: scope('packages'), docker: scope('docker'), schedule,
    }};
}
