import '../css/app.css';
import './i18n';
import { createInertiaApp, router } from '@inertiajs/react';
import { productName } from '@/components/Controls';
import Frame from '@/layouts/Frame';

// On plain LAN HTTP Inertia has no Web Crypto key to revoke on logout.
// Prefer the fresh server page on boot and revalidate plaintext history visits.
if (history.state?.page?.component) history.replaceState(null, '');
window.addEventListener(
    'popstate',
    (event) => {
        if (!event.state?.page?.component) return;
        event.stopImmediatePropagation();
        history.replaceState(null, '');
        location.reload();
    },
    { capture: true },
);

// A browser can restore the entire document without running the app again.
window.addEventListener('pagehide', (event) => {
    if (event.persisted) document.documentElement.hidden = true;
});
window.addEventListener('pageshow', (event) => {
    if (event.persisted) location.reload();
});

void createInertiaApp({
    serverHead: true,
    title: (title) => (title ? `${title} · ${productName}` : productName),
    progress: { color: '#ff7248' },
    layout: () => Frame,
});

if (import.meta.env.DEV) {
    document.addEventListener('laravel:restarted', (event) => {
        event.preventDefault();
        router.reload();
    });
}
