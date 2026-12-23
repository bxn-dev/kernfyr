const paths = {
    plus: 'M12 5v14M5 12h14',
    minus: 'M5 12h14',
    cross: 'm6 6 12 12M6 18 18 6',
    arrow: 'M4 12h16m-7-7 7 7-7 7',
    next: 'm9 6 6 6-6 6',
    confirm: 'm4 12 5 5 11-11',
    play: 'm7 4 12 8L7 20z',
    pause: 'M8 5v14m8-14v14',
    search: 'm16 16 5 5M3 10.5a7.5 7.5 0 1 0 15 0 7.5 7.5 0 1 0-15 0',
    scan: 'M3 9V4h5m8 0h5v5M3 15v5h5m8 0h5v-5M2 12h20',
    edit: 'm14 6 4 4m-15 11 5-1L21 7l-4-4L4 16z',
    trash: 'M3 6h18m-12 0V3h6v3m-10 0 1 15h12l1-15m-9 4v7m4-7v7',
    eye: 'M2 12q10-16 20 0-10 16-20 0M9 12a3 3 0 1 0 6 0 3 3 0 1 0-6 0',
    hide: 'm3 3 18 18M10 5q6-2 12 7l-3 4m-4 3Q8 21 2 12l4-5',
    power: 'M12 2v10M6.5 5a9 9 0 1 0 11 0',
    download: 'M12 3v12m-5-5 5 5 5-5M4 15v5h16v-5',
    copy: 'M8 8h13v13H8zM4 16H3V3h13v1',
    settings: 'M3 6h4m4 0h10M3 18h10m4 0h4M7 3h4v6H7zM13 15h4v6h-4z',
    monitor: 'M3 4h18v13H3zM8 21h8m-4-4v4',
    database: 'M3 3h18v7H3zM3 14h18v7H3zM6 6.5h2M6 17.5h2',
    layers: 'm2 7 10-5 10 5-10 5zM2 12l10 5 10-5M2 17l10 5 10-5',
    jobs: 'M4 6h5m6 0h5M4 18h5m6 0h5M12 9v6M9 3h6v6H9zM9 15h6v6H9z',
    clock: 'M3 12a9 9 0 1 0 18 0 9 9 0 1 0-18 0m9-5v5l4 2',
    pulse: 'M1 12h6l3-9 4 18 3-9h6',
    shield: 'M12 2 3 6v4q0 8 9 12 9-4 9-12V6zM9 12l2 2 4-5',
    box: 'm12 2 9 5v10l-9 5-9-5V7zM3 7l9 5 9-5m-9 5v10m-5-17 9 5',
    fit: 'M8 3H3v5m13-5h5v5M8 21H3v-5m13 5h5v-5M8 8h8v8H8z',
    enter: 'M10 4h10v16H10m3-8H2m5-5 6 5-6 5',
    reload: 'M20 10a8 8 0 1 0-1 7M20 4v6h-6',
    warning: 'M12 3 2 21h20zM12 10v4m0 3v.1',
};

export type SymbolName = keyof typeof paths;

export function Icon({ icon, size = 17 }: { icon: SymbolName; size?: number }) {
    return (
        <svg
            width={size}
            height={size}
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeLinecap="round"
            strokeLinejoin="round"
            strokeWidth="1.7"
            aria-hidden="true"
        >
            <path d={paths[icon]} />
        </svg>
    );
}
