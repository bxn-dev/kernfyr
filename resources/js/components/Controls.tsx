import { createContext, useContext, useId, useLayoutEffect, useRef, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { translateMessage } from '@/messages';
import { Icon, type SymbolName } from './Icon';

export const productName = 'Kernfyr';

export function Brand() {
    return (
        <span className="brand">
            <img src="/kernfyr.svg" alt="" width="31" height="31" />
            {productName}
        </span>
    );
}

export function SkipLink({ to, children }: { to: string; children: string }) {
    return (
        <a
            className="skip"
            href={`#${to}`}
            onClick={(event) => {
                const target = document.getElementById(to);
                if (!target) return;
                // Inertia resets every scroll region on a native fragment navigation.
                event.preventDefault();
                target.tabIndex = -1;
                target.focus();
                // Focusing a long list can put its first rows above the viewport.
                if (target.getBoundingClientRect().top < 0) target.scrollIntoView({ block: 'start' });
            }}
        >
            {children}
        </a>
    );
}

export function Empty({ icon, title, children }: { icon: SymbolName; title: string; children?: ReactNode }) {
    return (
        <div className="empty">
            <Icon icon={icon} size={29} />
            <h3>{title}</h3>
            {children}
        </div>
    );
}

export function Search({
    label,
    placeholder = label,
    value,
    onChange,
}: {
    label: string;
    placeholder?: string;
    value: string;
    onChange: (value: string) => void;
}) {
    return (
        <label className="search">
            <Icon icon="search" />
            <input
                type="search"
                value={value}
                onChange={(e) => onChange(e.target.value)}
                aria-label={label}
                placeholder={placeholder}
            />
        </label>
    );
}

export function ErrorMessage({ children }: { children?: ReactNode }) {
    const { t } = useTranslation();
    return children ? (
        <p role="alert" className="notice err">
            {typeof children === 'string' ? translateMessage(t, children) : children}
        </p>
    ) : null;
}

export const ConnectionIssue = createContext('');

// Keep the selection in its own scroll region without shifting the whole page.
export function revealSelection(view: HTMLElement) {
    const node = view.querySelector('[aria-current]');
    if (!node) return;
    const rect = node.getBoundingClientRect();
    const box = view.getBoundingClientRect();
    if (rect.left < box.left || rect.right > box.right)
        view.scrollLeft += rect.left + rect.width / 2 - (box.left + box.width / 2);
    if (rect.top < box.top || rect.bottom > box.bottom)
        view.scrollTop += rect.top + rect.height / 2 - (box.top + box.height / 2);
}

export function ConnectionWarning() {
    const { t } = useTranslation();
    const issue = useContext(ConnectionIssue);
    return issue ? (
        <div className="connection" role="alert">
            <Icon icon="warning" />
            <span>{issue}</span>
            <button type="button" onClick={() => location.reload()}>
                {t('common.reload')}
            </button>
        </div>
    ) : null;
}

export function Dialog({ title, children, close }: { title: string; children: ReactNode; close: () => void }) {
    const { t } = useTranslation();
    const label = useId();
    const ref = useRef<HTMLDialogElement>(null);
    // Close before React detaches the dialog so the browser restores focus.
    useLayoutEffect(() => {
        const dialog = ref.current!;
        dialog.showModal();
        return () => dialog.close();
    }, []);

    return (
        <dialog ref={ref} aria-labelledby={label} onCancel={close}>
            <div className="dialog-head">
                <h2 id={label}>{title}</h2>
                <button className="plain square" type="button" aria-label={t('common.close')} onClick={close}>
                    <Icon icon="cross" size={22} />
                </button>
            </div>
            <div className="dialog-body">
                <ConnectionWarning />
                {children}
            </div>
        </dialog>
    );
}

export function Actions({
    cancel,
    label,
    disabled,
    danger,
    back,
}: {
    cancel: () => void;
    label: string;
    disabled?: boolean;
    danger?: boolean;
    back?: boolean;
}) {
    const { t } = useTranslation();
    return (
        <div className="actions">
            <button type="button" onClick={cancel}>
                {back ? t('common.back') : t('common.cancel')}
            </button>
            <button className={danger ? 'danger' : 'primary'} type="submit" disabled={disabled}>
                {label}
            </button>
        </div>
    );
}
