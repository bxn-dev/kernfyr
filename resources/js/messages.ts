import type { ParseKeys, TFunction } from 'i18next';
import german from './locales/de.json' with { type: 'json' };

// The controller and existing agents send German text, including in saved history.
const messages = new Map(
    Object.entries(german.messages).map(([key, text]) => [text, key as keyof typeof german.messages]),
);

// Match the agent's templates, never user-provided data as a regular expression.
const reports = Object.entries(german.reports).map(([key, template]) => {
    const pattern = template.split(/{{(\w+)}}/).map((part, index) => {
        if (index % 2 === 0) return part.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
        if (part === 'detail' || key === 'missingSource') return `(?<${part}>.+)`;
        return `(?<${part}>${part === 'name' ? '\\S+' : '\\d+'})`;
    });
    return {
        key: `reports.${key.replace(/_(one|other)$/, '')}` as ParseKeys,
        pattern: new RegExp(`^${pattern.join('')}$`),
    };
});

function phrase(t: TFunction, text: string, nested = false): string | undefined {
    const key = messages.get(text);
    if (key) return t(`messages.${key}`);

    for (const report of reports) {
        const values = report.pattern.exec(text)?.groups;
        if (!values) continue;
        if (values.detail && !nested) values.detail = phrase(t, values.detail, true) ?? values.detail;
        return t(report.key, { ...values, count: values.count ? Number(values.count) : undefined });
    }

    // A project or cleanup step can prefix an error, but "Projekte: …" is a report.
    const prefix = !nested && /^([\w.-]+|Erneute Prüfung): (.+)$/.exec(text);
    if (prefix) {
        const label = prefix[1] === 'Erneute Prüfung' ? t('messages.recheck') : prefix[1];
        const detail = phrase(t, prefix[2], true);
        if (detail || label !== prefix[1]) return `${label}: ${detail ?? prefix[2]}`;
    }
}

export function translateMessage(t: TFunction, text: string): string {
    return text
        .split(/ (?=Autoremove: |Autoclean: |Erneute Prüfung: )/)
        .map((part) => {
            const translated = phrase(t, part);
            if (translated) return translated;
            // Docker can append any diagnostic after a successful one-sentence APT result.
            const end = part.indexOf('. ');
            if (end < 0) return part;
            const apt = phrase(t, part.slice(0, end + 1));
            const docker = part.slice(end + 2);
            return apt ? `${apt} ${phrase(t, docker) ?? docker}` : part;
        })
        .join(' ');
}
