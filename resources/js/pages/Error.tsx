import { Head, Link } from '@inertiajs/react';
import { useTranslation } from 'react-i18next';
import { Brand } from '@/components/Controls';

export default function Error({ error }: { error: { status: number; message: string } }) {
    const { t } = useTranslation();
    const title = error.status === 404 ? t('error.notFound') : t('error.unavailable');
    return (
        <main className="mx-auto grid min-h-dvh max-w-md content-center justify-items-start gap-5 p-6">
            <Head title={title} />
            <Brand />
            <span className="eyebrow">{t('error.status', { status: error.status })}</span>
            <h1>{title}</h1>
            <Link href="/" className="button primary">
                {t('error.home')}
            </Link>
        </main>
    );
}
