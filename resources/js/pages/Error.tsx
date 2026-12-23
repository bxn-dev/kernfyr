import { Head, Link } from '@inertiajs/react';
import { Brand } from '@/components/Controls';

export default function Error({ error }: { error: { status: number; message: string } }) {
    const title = error.status === 404 ? 'Seite nicht gefunden' : 'Seite nicht verfügbar';
    return (
        <main className="mx-auto grid min-h-dvh max-w-md content-center justify-items-start gap-5 p-6">
            <Head title={title} />
            <Brand />
            <span className="eyebrow">Fehler {error.status}</span>
            <h1>{title}</h1>
            <Link href="/" className="button primary">
                Zur Übersicht
            </Link>
        </main>
    );
}
