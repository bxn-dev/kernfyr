import { Form, Head } from '@inertiajs/react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Brand, ErrorMessage } from '@/components/Controls';
import { Icon } from '@/components/Icon';
import { Signal } from '@/components/Signal';

function Password({ name, label, setup }: { name: string; label: string; setup: boolean }) {
    const { t } = useTranslation();
    const [reveal, setReveal] = useState(false);
    const toggle = name === 'password' ? (reveal ? 'hide' : 'show') : reveal ? 'hideRepeat' : 'showRepeat';
    return (
        <div>
            <label htmlFor={name}>{label}</label>
            <div className="password">
                <input
                    id={name}
                    name={name}
                    type={reveal ? 'text' : 'password'}
                    required
                    autoComplete={setup ? 'new-password' : 'current-password'}
                    minLength={setup ? 12 : undefined}
                    aria-describedby={setup ? 'policy' : undefined}
                />
                <button
                    type="button"
                    className="plain square"
                    aria-controls={name}
                    aria-label={t(`login.${toggle}`)}
                    onClick={() => setReveal(!reveal)}
                >
                    <Icon icon={reveal ? 'hide' : 'eye'} size={19} />
                </button>
            </div>
        </div>
    );
}

export default function Login({ setup }: { setup: boolean }) {
    const { t } = useTranslation();
    const title = setup ? t('login.setup') : t('login.signIn');
    return (
        <main className="access">
            <Head title={title} />
            <div className="access-form">
                <Brand />
                <Form action={setup ? '/einrichten' : '/anmelden'} method="post" resetOnSuccess key={String(setup)}>
                    {({ errors, processing }) => (
                        <>
                            <div>
                                <span className="eyebrow">{setup ? t('login.first') : t('login.admin')}</span>
                                <h1>{title}</h1>
                                {setup && <p id="policy">{t('login.policy')}</p>}
                            </div>
                            <input type="hidden" name="username" value="admin" autoComplete="username" />
                            <Password name="password" label={t('login.password')} setup={setup} />
                            {setup && <Password name="password_confirmation" label={t('login.repeat')} setup />}
                            <ErrorMessage>{errors.password}</ErrorMessage>
                            <button className="primary" type="submit" disabled={processing}>
                                {setup ? t('login.create') : title} <Icon icon="arrow" size={20} />
                            </button>
                        </>
                    )}
                </Form>
            </div>
            <div className="access-signal" aria-hidden="true">
                <Signal lane={setup ? 3 : 1} />
            </div>
        </main>
    );
}
