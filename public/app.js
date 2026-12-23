import { dashboard, route, shell } from './dashboard.js';
import { confirmCompose, confirmRemoval, confirmUpdate, credentials, enrollment, install, loopback } from './forms.js';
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
            data = {...fleet, runs, search: data?.search ?? '', filter: fleet.targets.some(t => t.id === data?.filter) ? data.filter : ''};
            render();
        }
        document.querySelector('#connection').replaceChildren();
    } catch (error) {
        if (current !== sequence) return;
        const banner = document.querySelector('#connection');
        banner.innerHTML = `<div class="notice warning">${escape(error.message)} ${data ? 'Der angezeigte Stand kann veraltet sein.' : ''}
            <button data-action="refresh">Erneut versuchen</button></div>`;
    } finally {
        if (current === sequence && !paused && !document.hidden) {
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
}

function render(navigation = false) {
    if (!data) return;
    const view = document.querySelector('#view');
    const {history, target, detail} = route(data.targets);
    const active = document.activeElement;
    const focused = view.contains(active);
    const cursor = active.id === 'search' ? [active.selectionStart, active.selectionEnd] : null;
    const open = new Set(Array.from(view.querySelectorAll('details[open]'), el => el.dataset.job));
    const scroll = view.querySelector('.list')?.scrollTop ?? 0;
    document.title = `${history ? 'Verlauf' : detail ? target.label || target.report.hostname : 'Übersicht'} · Updater`;
    for (const link of document.querySelectorAll('.topbar nav a')) {
        if ((link.id === 'nav-history') === history) link.setAttribute('aria-current', 'page');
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
            (active.dataset.action && el.dataset.action === active.dataset.action && el.dataset.plan === active.dataset.plan) ||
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
    const focus = dialog.querySelector('#enroll input') ?? dialog.querySelector('h2');
    focus.focus({preventScroll: true});
}

function close() {
    dialog.close();
    const previous = Array.from(app.querySelectorAll('[data-action]')).find(el =>
        el.dataset.action === originButton?.action && el.dataset.plan === originButton.plan);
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
    switch (button.dataset.action) {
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
        case 'remove': return show(confirmRemoval(target));
        case 'upgrade': return show(confirmUpdate(target));
        case 'compose_update':
        case 'compose_major': return show(confirmCompose(target, button.dataset.plan));
        case 'compose_scan':
        case 'scan':
            await api(`targets/${target.id}/jobs`, 'POST', {action: button.dataset.action});
            notify(button.dataset.action === 'scan' ? 'Paketprüfung angefordert.' : 'Docker-Prüfung angefordert.');
            return refresh();
    }
}

document.addEventListener('click', async event => {
    const button = event.target.closest('button[data-action]');
    if (!button || button.disabled) return;
    const wait = ['logout', 'scan', 'compose_scan', 'refresh'].includes(button.dataset.action);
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
        case 'upgrade':
        case 'compose_update':
        case 'compose_major':
            await api(`targets/${form.dataset.id}/jobs`, 'POST', {action: form.id, plan: form.dataset.plan});
            close();
            notify('Update angefordert.');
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
        form.removeAttribute('aria-busy');
        button.disabled = false;
        button.textContent = label;
    }
});

document.addEventListener('input', ({target}) => {
    if (target.id === 'search') { data.search = target.value; filterList(); }
    if (target.id === 'filter') { data.filter = target.value; render(); }
});
window.addEventListener('hashchange', () => { close(); render(true); });
dialog.addEventListener('cancel', event => { event.preventDefault(); close(); });
document.addEventListener('visibilitychange', () => {
    clearTimeout(timer);
    if (!document.hidden && !paused) refresh();
});
start();
