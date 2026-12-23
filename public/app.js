import { dashboard, route, shell } from './dashboard.js';
import { addPackage, confirmCompose, confirmRemoval, confirmUpdate, credentials, deploy, enrollment, install, installation, loopback } from './forms.js';
import { automationEdit, confirmDelete, groupEditor, ruleEditor, settings, setupRule } from './planner.js';
import { busy, escape, icon } from './ui.js';

const app = document.querySelector('#app');
const dialog = document.querySelector('#dialog');
const toast = document.querySelector('#toast');
let session;
let data;
let sequence = 0;
let paused = false;
let local = loopback();
let originButton;
let notifyTimer;
let timer;
let lookup;

function notify(text) {
    clearTimeout(notifyTimer);
    toast.textContent = text;
    notifyTimer = setTimeout(() => { toast.textContent = ''; }, 4500);
}

async function api(path, method = 'GET', body, headers = {}) {
    const options = {method, headers: {Accept: 'application/json', ...headers}, cache: 'no-store'};
    if (method !== 'GET') {
        options.headers['X-CSRF-TOKEN'] = session.csrf;
        options.headers['Content-Type'] = 'application/json';
        options.body = JSON.stringify(body ?? {});
    }
    let response;
    try {
        response = await fetch('/api/' + path, {...options, signal: AbortSignal.timeout(20000)});
    } catch {
        throw new Error(method === 'GET' ? 'Zentrale nicht erreichbar.' : 'Keine Antwort. Prüfe den aktuellen Stand, bevor du es erneut versuchst.');
    }
    const result = await response.json().catch(() => null);
    if (response.status === 419 || (response.status === 401 && path !== 'login')) {
        await start();
        throw new Error('Sitzung abgelaufen. Bitte erneut anmelden.');
    }
    if (response.status === 429) throw new Error('Zu viele Versuche. Bitte warte eine Minute.');
    if (!response.ok || !result) {
        throw new Error(response.status < 500 && result?.message || 'Anfrage fehlgeschlagen. Prüfe die Protokolle der Zentrale.');
    }
    return result;
}

async function start() {
    sequence++;
    clearTimeout(timer);
    dialog.close();
    dialog.replaceChildren();
    data = null;
    session = null;
    paused = false;
    app.innerHTML = '<div class="loading" role="status">Zentrale wird geladen …</div>';
    try {
        session = await api('session');
        if (session.authenticated) return enter();
        app.innerHTML = credentials(session.setup);
        document.title = `${session.setup ? 'Zentrale einrichten' : 'Anmelden'} · Updater`;
        document.querySelector('#password').focus({preventScroll: true});
    } catch (error) {
        app.innerHTML = `<div class="loading" role="alert">${escape(error.message)} <button data-action="retry">Erneut versuchen</button></div>`;
    }
}

function enter() {
    session.authenticated = true;
    app.innerHTML = shell();
    liveButton();
    return refresh();
}

function liveButton() {
    const button = document.querySelector('#live');
    const title = paused ? 'Live-Ansicht fortsetzen' : 'Live-Ansicht pausieren';
    button.title = title;
    button.setAttribute('aria-label', title);
    button.innerHTML = paused ? `${icon('play', 16)} Pausiert` : `<i></i> Live ${icon('pause', 15)}`;
}

async function refresh() {
    clearTimeout(timer);
    if (!session?.authenticated) return;
    const current = ++sequence;
    try {
        const headers = data ? {'X-Updater-Revision': data.revision} : {};
        const fleet = await api('fleet', 'GET', undefined, headers);
        if (current !== sequence) return;
        if (fleet.targets) {
            const {runs} = await api('history');
            if (current !== sequence) return;
            fleet.targets.sort((a, b) => (a.label || a.report.hostname).localeCompare(b.label || b.report.hostname, 'de', {numeric: true}));
            if (data) announceJobs(data.targets, fleet.targets);
            data = {...fleet, runs, search: data?.search ?? '', serviceSearch: data?.serviceSearch ?? '',
                filter: fleet.targets.some(t => t.id === data?.filter) ? data.filter : ''};
            render();
        }
        finishDialogJob();
        document.querySelector('#connection').replaceChildren();
    } catch (error) {
        if (current !== sequence) return;
        const banner = document.querySelector('#connection');
        banner.innerHTML = `<div class="notice warning">${escape(error.message)} ${data ? 'Der angezeigte Stand kann veraltet sein.' : ''}
            <button data-action="refresh">Erneut versuchen</button></div>`;
    } finally {
        if (current === sequence && (!paused || dialog.querySelector('[data-pending]')) && !document.hidden) {
            timer = setTimeout(refresh, data?.targets.some(t => t.online && busy(t)) ? 900 : 3500);
        }
    }
}

function announceJobs(before, after) {
    for (const t of after) {
        const old = before.find(o => o.id === t.id);
        const last = t.report.state.last;
        if (old && last && last.progress.job.id !== old.report.state.last?.progress.job.id) {
            notify(`${t.label || t.report.hostname}: ${last.detail}`);
        }
    }
}

function filterList() {
    let found = false;
    const term = data.search.trim().toLocaleLowerCase();
    for (const el of document.querySelectorAll('.target')) {
        el.hidden = !el.dataset.search.includes(term);
        if (!el.hidden) found = true;
    }
    const none = document.querySelector('#no-results');
    if (none) none.hidden = found;
    const units = document.querySelectorAll('.units [data-unit]');
    const serviceTerm = data.serviceSearch.trim().toLowerCase();
    let matches = 0;
    for (const el of units) {
        el.hidden = !el.dataset.unit.toLowerCase().includes(serviceTerm);
        if (!el.hidden) matches++;
    }
    const empty = document.querySelector('#no-services');
    if (empty) empty.hidden = matches > 0;
}

function sameAction(el, previous) {
    return previous?.action && el.dataset.action === previous.action &&
        el.dataset.plan === previous.plan && el.dataset.service === previous.service;
}

function render(navigation = false) {
    if (!data) return;
    const view = document.querySelector('#view');
    const {section, target, detail} = route(data.targets);
    const active = document.activeElement;
    const focused = view.contains(active);
    const cursor = active.type === 'search' ? [active.selectionStart, active.selectionEnd] : null;
    const open = new Set(Array.from(view.querySelectorAll('details[open]'), el => el.dataset.job));
    const scroll = view.querySelector('.list')?.scrollTop ?? 0;
    const titles = {history: 'Verlauf', jobs: 'Jobs', home: detail ? target.label || target.report.hostname : 'Übersicht'};
    document.title = `${titles[section]} · Updater`;
    for (const link of document.querySelectorAll('.topbar nav a')) {
        if (link.id === `nav-${section}`) link.setAttribute('aria-current', 'page');
        else link.removeAttribute('aria-current');
    }
    view.innerHTML = dashboard(data);
    filterList();
    const list = view.querySelector('.list');
    if (list) list.scrollTop = scroll;
    view.querySelectorAll('details').forEach(el => { el.open = open.has(el.dataset.job); });
    if (navigation) {
        const heading = view.querySelector('.detail h2') ?? view.querySelector('h1');
        heading.tabIndex = -1;
        heading.focus({preventScroll: true});
        if (matchMedia('(max-width: 760px)').matches) window.scrollTo(0, 0);
    } else if (focused) {
        const next = Array.from(view.querySelectorAll('button, a, input, select, summary')).find(el =>
            (active.id && el.id === active.id) ||
            (active.href && el.href === active.href) ||
            sameAction(el, active.dataset) ||
            (active.parentElement?.dataset.job && el.parentElement?.dataset.job === active.parentElement.dataset.job));
        next?.focus({preventScroll: true});
        if (cursor) next?.setSelectionRange(...cursor);
    }
}

function show(content) {
    if (!dialog.open) originButton = document.activeElement.dataset;
    dialog.innerHTML = content;
    if (!dialog.open) dialog.showModal();
    dialog.scrollTop = 0;
    const focus = dialog.querySelector('input:not([type=checkbox])') ?? dialog.querySelector('h2');
    focus.focus({preventScroll: true});
}

function close() {
    if (!dialog.open) return;
    dialog.close();
    dialog.replaceChildren();
    clearTimeout(lookup);
    const previous = Array.from(app.querySelectorAll('[data-action]')).find(el => sameAction(el, originButton));
    previous?.focus({preventScroll: true});
}

function navigate(hash) {
    if (location.hash === hash) render(true);
    else location.hash = hash;
}

async function copyCommand(button) {
    const command = document.querySelector('#command');
    try {
        await navigator.clipboard.writeText(command.textContent);
        button.innerHTML = `${icon('check')} Kopiert`;
    } catch {
        const range = document.createRange();
        range.selectNodeContents(command);
        const selection = getSelection();
        selection.removeAllRanges();
        selection.addRange(range);
        button.textContent = 'Text markiert – manuell kopieren';
    }
}

async function action(button) {
    const target = data && route(data.targets).target;
    const {action, plan, service} = button.dataset;
    switch (action) {
        case 'retry': return start();
        case 'refresh': return refresh();
        case 'live':
            paused = !paused;
            liveButton();
            if (!paused) return refresh();
            clearTimeout(timer);
            sequence++;
            return;
        case 'logout':
            await api('logout', 'POST');
            history.replaceState(null, '', '/');
            return start();
        case 'reveal': {
            const input = document.getElementById(button.getAttribute('aria-controls'));
            const reveal = input.type === 'password';
            input.type = reveal ? 'text' : 'password';
            button.setAttribute('aria-label', `${input.labels[0].textContent} ${reveal ? 'ausblenden' : 'anzeigen'}`);
            button.innerHTML = icon(reveal ? 'hide' : 'eye');
            return;
        }
        case 'add':
        case 'previous': return show(install(data.central, local));
        case 'local':
        case 'url':
            local = button.dataset.action === 'local';
            show(install(data.central, local));
            dialog.querySelector('[aria-pressed="true"]').focus();
            return;
        case 'copy': return copyCommand(button);
        case 'next': return show(enrollment());
        case 'close': return close();
        case 'settings': return show(settings(data));
        case 'group': return show(groupEditor(data, plan));
        case 'rule':
            show(ruleEditor(data, plan));
            setupRule(dialog.querySelector('form'), data, plan);
            return;
        case 'delete_group':
        case 'delete_rule': return show(confirmDelete(data, action, plan));
        case 'pause':
        case 'run': {
            const paused = action === 'pause' ? button.dataset.paused === 'true' : undefined;
            await api('automation', 'POST', {action, id: plan, paused});
            notify(action === 'run' ? 'Job gestartet.' : paused ? 'Zeitplan pausiert.' : 'Zeitplan fortgesetzt.');
            return refresh();
        }
        case 'deploy': return show(deploy(target));
        case 'preview': return show(addPackage(target));
        case 'pick': {
            const input = dialog.querySelector('#package');
            input.value = button.textContent;
            input.focus();
            dialog.querySelector('#suggestions').replaceChildren();
            return;
        }
        case 'installation': return show(installation(target));
        case 'remove': return show(confirmRemoval(target));
        case 'upgrade': return show(confirmUpdate(target, data.automation.apt));
        case 'compose_update':
        case 'compose_major': return show(confirmCompose(target, button.dataset.plan));
        case 'compose_scan':
        case 'inventory':
        case 'start_stack':
        case 'start_service':
        case 'scan':
            await api(`targets/${target.id}/jobs`, 'POST', {
                action, unit: action === 'start_service' ? plan : undefined,
                project: action === 'start_stack' ? plan : undefined, service: service || undefined,
            });
            notify('Auftrag gesendet.');
            return refresh();
    }
}

document.addEventListener('click', async event => {
    const button = event.target.closest('button[data-action]');
    if (!button || button.disabled) return;
    const wait = ['logout', 'scan', 'compose_scan', 'refresh', 'inventory', 'start_service', 'start_stack', 'run', 'pause'].includes(button.dataset.action);
    if (wait) button.disabled = true;
    try {
        await action(button);
    } catch (error) {
        notify(error.message);
        if (session?.authenticated) await refresh();
    } finally {
        if (wait) button.disabled = false;
    }
});

// Keep the editor open while the agent validates a stack or an installation.
// Closing it is always possible; the job keeps running on the guest.
function finishDialogJob() {
    const form = dialog.querySelector('form[data-pending]');
    if (!form) return;
    const t = data.targets.find(t => t.id === form.dataset.id);
    const job = form.dataset.pending;
    const last = t?.report.state.last;
    const button = form.querySelector('[type=submit]');
    if (t?.online && busy(t) && last?.progress.job.id !== job) {
        button.textContent = t.report.state.running?.step ?? 'Warte auf Agent …';
        return;
    }
    if (t?.online && last?.progress.job.id === job && last.result === 'success') {
        if (form.id === 'preview' && t.report.state.install) {
            if (t.report.state.pending_ack) return;
            return show(installation(t));
        }
        return close();
    }
    const error = form.querySelector('.form-error');
    error.textContent = last?.progress.job.id === job ? last.detail : 'Auftrag nicht bestätigt. Prüfe den Verlauf.';
    delete form.dataset.pending;
    form.removeAttribute('aria-busy');
    for (const input of form.querySelectorAll('input, textarea')) input.readOnly = false;
    button.disabled = false;
    button.textContent = form.dataset.submit;
    error.scrollIntoView({block: 'nearest'});
}

async function submit(form, values) {
    switch (form.id) {
        case 'setup':
        case 'login': {
            if (form.id === 'setup' && values.password !== values.again) {
                form.elements.again.focus();
                throw new Error('Die Passwörter stimmen nicht überein.');
            }
            const {csrf} = await api(form.id, 'POST', {password: values.password});
            session.csrf = csrf;
            return enter();
        }
        case 'enroll': {
            const {id} = await api('targets', 'POST', {...values, port: Number(values.port)});
            data.search = '';
            close();
            notify('System verbunden.');
            await refresh();
            return navigate(`#/system/${id}`);
        }
        case 'settings':
        case 'rule':
        case 'group':
        case 'delete_group':
        case 'delete_rule':
            await api('automation', 'POST', automationEdit(form));
            close();
            notify(form.id.startsWith('delete_') ? 'Gelöscht.' : 'Gespeichert.');
            return refresh();
        case 'deploy':
        case 'preview': {
            const stack = form.id === 'deploy';
            const path = `targets/${form.dataset.id}/${stack ? 'deploy' : 'jobs'}`;
            const {job} = await api(path, 'POST', stack ? values : {action: 'preview', package: values.package.trim()});
            if (form.isConnected) {
                form.dataset.pending = job;
                for (const input of form.querySelectorAll('input, textarea')) input.readOnly = true;
                form.querySelector('#suggestions')?.replaceChildren();
            }
            return refresh();
        }
        case 'install':
        case 'upgrade':
        case 'compose_update':
        case 'compose_major':
            await api(`targets/${form.dataset.id}/jobs`, 'POST', {action: form.id, plan: form.dataset.plan});
            close();
            notify(form.id === 'install' ? 'Installation gestartet.' : 'Update angefordert.');
            return refresh();
        case 'remove':
            await api(`targets/${form.dataset.id}`, 'DELETE');
            close();
            notify('System entfernt.');
            await refresh();
            return navigate('#/');
    }
}

document.addEventListener('submit', async event => {
    event.preventDefault();
    const form = event.target;
    if (form.hasAttribute('aria-busy')) return;
    form.setAttribute('aria-busy', 'true');
    const error = form.querySelector('.form-error');
    error.textContent = '';
    const button = form.querySelector('[type=submit]');
    const label = button.textContent;
    form.dataset.submit = label;
    button.disabled = true;
    button.textContent = form.id === 'enroll' ? 'Verbinde …' : 'Bitte warten …';
    try {
        await submit(form, Object.fromEntries(new FormData(form)));
    } catch (failure) {
        if (form.isConnected && (!dialog.contains(form) || dialog.open)) {
            error.textContent = failure.message;
            error.scrollIntoView({block: 'nearest'});
        } else notify(failure.message);
        if (session?.authenticated) await refresh();
    } finally {
        if (!form.dataset.pending) {
            form.removeAttribute('aria-busy');
            button.disabled = false;
            button.textContent = label;
        }
    }
});

function suggest(input) {
    clearTimeout(lookup);
    const prefix = input.value.trim();
    const list = dialog.querySelector('#suggestions');
    list.replaceChildren();
    if (!/^[a-z0-9][a-z0-9.+-]+$/.test(prefix)) return;
    lookup = setTimeout(async () => {
        if (!input.isConnected || input.readOnly) return;
        const current = () => input.isConnected && input.value.trim() === prefix && !input.readOnly;
        try {
            const {names} = await api(`targets/${input.form.dataset.id}/packages`, 'POST', {prefix});
            if (current()) {
                list.innerHTML = names.map(n => `<button type="button" class="plain" data-action="pick">${escape(n)}</button>`).join('') || '<p>Keine passenden Pakete.</p>';
            }
        } catch (error) {
            if (current()) list.textContent = error.message;
        }
    }, 250);
}

document.addEventListener('input', ({target}) => {
    if (target.id === 'search') { data.search = target.value; filterList(); }
    if (target.id === 'package') suggest(target);
    if (target.id === 'service-search') { data.serviceSearch = target.value; filterList(); }
    if (target.id === 'filter') { data.filter = target.value; render(); }
});
window.addEventListener('hashchange', () => { close(); if (data) data.serviceSearch = ''; render(true); });
dialog.addEventListener('cancel', event => { event.preventDefault(); close(); });
document.addEventListener('visibilitychange', () => {
    clearTimeout(timer);
    if (!document.hidden && (!paused || dialog.querySelector('[data-pending]'))) refresh();
});
start();
