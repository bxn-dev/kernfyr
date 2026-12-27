// Fixed examples so the same selection can be compared across all four drawings.
const systems = [
    {
        os: 'Debian 12',
        arch: 'x86_64',
        time: '17:20',
        packages: [
            ['libssl3', '3.0.18-1~deb12u1', '3.0.18-1~deb12u2', 'Sicherheit'],
            ['openssl', '3.0.18-1~deb12u1', '3.0.18-1~deb12u2', 'Sicherheit'],
            ['tzdata', '2025b-0+deb12u2', '2026a-0+deb12u1', 'Standard'],
        ],
        images: [
            ['caddy', '2.10.0', '2.10.2', 'proxy'],
            ['postgres', '17.6', '17.7', 'wiki'],
        ],
    },
    {
        os: 'Ubuntu 24.04',
        arch: 'x86_64',
        time: '17:17',
        packages: [
            ['openssh-server', '1:9.6p1-3ubuntu13.13', '1:9.6p1-3ubuntu13.14', 'Sicherheit'],
            ['git', '1:2.43.0-1ubuntu7.2', '1:2.43.0-1ubuntu7.3', 'Standard'],
            ['git-man', '1:2.43.0-1ubuntu7.2', '1:2.43.0-1ubuntu7.3', 'Standard'],
        ],
        images: [['forgejo', '13.0.1', '13.0.2', 'git']],
    },
    {
        os: 'Debian 13',
        arch: 'arm64',
        time: '17:12',
        packages: [
            ['sudo', '1.9.16p2-3', '1.9.16p2-3+deb13u1', 'Sicherheit'],
            ['tzdata', '2025b-4', '2026a-1', 'Standard'],
        ],
        images: [],
    },
    { os: 'Debian 12', arch: 'arm64', time: '14:08' },
];

const designs = [...document.querySelectorAll('nav a')];
const hosts = [...document.querySelectorAll('.hosts button')];
const areas = [...document.querySelectorAll('.areas button')];
const stacked = matchMedia('(max-width: 900px)');
let host = 0;
let area = 0;

function table(labels, rows) {
    const header = labels.map((label) => `<th>${label}</th>`).join('');
    const body = rows
        .map(
            (row) =>
                `<tr>${row
                    .map((value, i) => {
                        const text =
                            value === 'Sicherheit'
                                ? `<span class="security"><svg viewBox="0 0 24 24" aria-hidden="true"><use href="#shield"/></svg>${value}</span>`
                                : value;
                        return `<td data-label="${labels[i]}">${text}</td>`;
                    })
                    .join('')}</tr>`,
        )
        .join('');
    return `<table><thead><tr>${header}</tr></thead><tbody>${body}</tbody></table>`;
}

function showSelection() {
    const system = systems[host];
    const online = Boolean(system.packages);
    const name = hosts[host].querySelector('strong').textContent;
    const services = ['ssh', 'docker', 'systemd-timesyncd'].map((unit) => [unit, 'systemd', 'Aktiviert', 'Aktiv']);
    const counts = online
        ? [
              `${system.packages.length} Updates`,
              system.images.length === 1 ? '1 Update' : `${system.images.length} Updates`,
              `${services.length} aktiv`,
              'v0.5.0',
          ]
        : ['–', '–', '–', 'Offline'];

    hosts.forEach((button, i) => button.setAttribute('aria-pressed', i === host));
    areas.forEach((button, i) => {
        button.setAttribute('aria-pressed', i === area);
        button.querySelector('small').textContent = counts[i];
    });

    const details = online
        ? [
              () => table(['Paket', 'Installiert', 'Verfügbar', 'Typ'], system.packages),
              () =>
                  system.images.length
                      ? table(['Image', 'Installiert', 'Verfügbar', 'Projekt'], system.images)
                      : 'Alle Docker-Images sind aktuell.',
              () => table(['Dienst', 'Verwaltung', 'Autostart', 'Status'], services),
              () =>
                  table(
                      ['Agent', 'Version', 'Architektur', 'Verbindung'],
                      [['Kernfyr', 'v0.5.0', system.arch, 'Online']],
                  ),
          ][area]()
        : `${name} ist offline. Für diesen Bereich liegen keine aktuellen Daten vor.`;
    document.querySelector('.details').innerHTML = `
        <div>
            <h2>${name} · ${areas[area].querySelector('strong').textContent}</h2>
            <small>${system.os} · ${system.arch}</small>
            <small>${online ? 'Geprüft' : 'Letzter Kontakt'}: ${system.time}</small>
        </div>
        <div>${details}</div>`;
    showDesign();
}

function showDesign() {
    const active = designs.find((link) => link.hash === location.hash) ?? designs[0];
    for (const link of designs) {
        if (link === active) link.setAttribute('aria-current', 'page');
        else link.removeAttribute('aria-current');
    }
    document.title = `Kernfyr · ${active.textContent}`;
    window.drawTree(active.hash.slice(1), host, area, stacked.matches);
}

hosts.forEach(
    (button, i) =>
        (button.onclick = () => {
            host = i;
            showSelection();
        }),
);
areas.forEach(
    (button, i) =>
        (button.onclick = () => {
            area = i;
            showSelection();
        }),
);
window.addEventListener('hashchange', showDesign);
stacked.addEventListener('change', showDesign);
window.addEventListener('keydown', (event) => {
    if (!event.altKey && !event.ctrlKey && !event.metaKey && /^[1-4]$/.test(event.key)) {
        const design = designs[Number(event.key) - 1];
        if (designs.includes(document.activeElement)) design.focus();
        location.hash = design.hash;
    }
});
showSelection();
