// Only static paths go into icons. Text from a guest or the API is escaped at the view boundary.
const paths = {
    grid: 'M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z',
    history: 'M3 4v5h5 M3.5 9A9 9 0 1 1 3 15 M12 7v5l3 2',
    logout: 'M10 4H4v16h6 M9 12h12m-5-5 5 5-5 5',
    next: 'M5 12h14m-6-6 6 6-6 6',
    back: 'M19 12H5m6-6-6 6 6 6',
    plus: 'M5 12h14 M12 5v14',
    close: 'M6 6l12 12M6 18 18 6',
    check: 'm4 12 5 5L20 6',
    pause: 'M8 5v14M16 5v14',
    play: 'm6 4 14 8-14 8z',
    server: 'M3 4h18v6H3z M3 14h18v6H3z M6 7h1m-1 10h1',
    box: 'm12 2 9 5v10l-9 5-9-5V7z M3 7l9 5 9-5m-9 5v10M8 5l9 5',
    search: 'M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 1 1 15 0ZM16 16l5 5',
    scan: 'M21 5v5h-5M3 19v-5h5 M20.5 10A9 9 0 0 0 4 8 M3.5 14A9 9 0 0 0 20 16',
    update: 'M12 16V3m-6 6 6-6 6 6 M4 15v5h16v-5',
    shield: 'M12 2 4 5v6q0 7 8 11 8-4 8-11V5z M12 8v4m0 4v-.25',
    warning: 'M12 3 2 20h20z M12 9v4m0 3.5v-.25',
    info: 'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0Z M12 11v5m0-9v.25',
    chevron: 'm9 6 6 6-6 6',
    copy: 'M9 9h11v12H9z M5 16H4V3h11v2',
    download: 'M12 3v12m-5-5 5 5 5-5 M4 16v4h16v-4',
    lock: 'M5 10h14v11H5z M8 10V7a4 4 0 0 1 8 0v3 M12 14v3',
    trash: 'M4 6h16M9 6V3h6v3m-9 0 1 15h10l1-15M10 10v7m4-7v7',
    eye: 'M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12Z M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0Z',
    hide: 'm3 3 18 18 M6 6q-3 2-4 6s4 7 10 7q3 0 5-2M10 5q7-1 12 7l-2 3M10 10a3 3 0 0 0 4 4',
    nodes: 'M8 3h8v6H8z M2 16h7v5H2z M15 16h7v5h-7z M12 9v4m-7 3v-3h14v3',
    pulse: 'M2 12h5l3-9 4 18 3-9h5',
    settings: 'M3 7h3m5 0h10M3 17h10m5 0h3 M11 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0 M18 17a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0',
    calendar: 'M4 5h16v16H4z M8 3v4m8-4v4M4 10h16 M8 15l3 3 5-5',
    edit: 'M4 16 16 4a2.8 2.8 0 0 1 4 4L8 20l-5 1z M14 6l4 4',
};

export function icon(name, size = 18) {
    return `<svg class="icon ${name}" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${paths[name]}"/></svg>`;
}

export function escape(text) {
    return String(text).replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')
        .replaceAll('"', '&quot;').replaceAll("'", '&#39;');
}

export const brand = '<span class="brand"><img src="/mark.svg" width="32" height="32" alt="">Updater</span>';
export const name = t => escape(t.label || t.report.hostname);
export const address = t => escape(`${t.host.includes(':') ? `[${t.host}]` : t.host}:${t.port}`);
export const packages = n => `${n} ${n === 1 ? 'Paket' : 'Pakete'}`;
export const updates = t => t.report.state.plan?.packages.updates ?? [];
export const busy = t => t.queued || t.report.state.running || t.report.state.pending_ack;

const date = new Intl.DateTimeFormat('de-DE', {day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit'});
export function stamp(seconds) {
    const time = new Date(seconds * 1000);
    if (Number.isNaN(time.getTime())) return 'Unbekannt';
    return `<time datetime="${time.toISOString()}" title="${time.toLocaleString('de-DE')}">${date.format(time)}</time>`;
}

export function notice(text, tone = 'warning') {
    return `<div class="notice ${tone}">${icon(tone === 'info' ? 'info' : 'warning')}<span>${escape(text)}</span></div>`;
}

export function packageList(items) {
    return `<table class="packages">
        <thead><tr><th>Paket</th><th>Installiert</th><th>Zielversion</th></tr></thead>
        <tbody>${items.map(p => `<tr>
            <th scope="row"><span>${escape(p.name)}</span>${p.security ? `<small class="security">${icon('shield', 15)} Sicherheit</small>` : ''}</th>
            <td>${p.from ? escape(p.from) : '<span class="new">Neuinstallation</span>'}</td>
            <td>${icon('next', 15)}<span>${escape(p.to)}</span></td>
        </tr>`).join('')}</tbody>
    </table>`;
}

export function removalList(items, title) {
    if (!items?.length) return '';
    return `<div class="removals"><h3>${title} · ${packages(items.length)}</h3>
        <ul>${items.map(p => `<li><code>${escape(p.name)}:${escape(p.arch)}</code> <code>${escape(p.version)}</code></li>`).join('')}</ul></div>`;
}
