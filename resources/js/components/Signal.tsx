import { memo, useId } from 'react';

// Each lane is a bundle of fibres routed through the same engraved dial.
// The background geometry is constant, even while a report is in flight.
const half = 148;
const point = (r: number, a: number) => [Math.round(r * Math.cos(a) - 247), Math.round(half + r * Math.sin(a))];
const at = (r: number, a: number) => point(r, a).join(',');
const arc = (r: number) => `M${at(r, -0.34)} A${r} ${r} 0 0 1 ${at(r, 0.34)}`;
const line = (r: number, a: number, length: number) => `M${at(r, a)}L${at(r + length, a)}`;
const range = (n: number) => Array.from({ length: n }, (_, i) => i);

function cable(from: number[], to: number[], curve = 0.52) {
    const dx = Math.round((to[0] - from[0]) * curve);
    return `M${from.join(',')}C${from[0] + dx},${from[1]} ${to[0] - dx},${to[1]} ${to.join(',')}`;
}

const sectors = ['APT', 'COMPOSE', 'SYSTEMD', 'AGENT'];
const lanes = sectors.map((text, index) => {
    const angle = (index - 1.5) * 0.098;
    const y = 37 + index * 74;
    const a = angle - 0.042;
    const b = angle + 0.042;
    const fibre = (offset: number, source: number) => {
        const theta = angle + offset * 0.00155;
        return (
            cable([0, source + offset * 0.67], point(514, theta)) + cable(point(694, theta), [950, y + offset * 0.46])
        );
    };
    return {
        text,
        angle,
        y,
        band: `M${at(516, a)}L${at(692, a)} A692 692 0 0 1 ${at(692, b)}L${at(516, b)} A516 516 0 0 0 ${at(516, a)}`,
        fibre,
        bar: `M${at(691, a)} A691 691 0 0 1 ${at(691, b)}`,
    };
});

const scale = range(181)
    .map((i) => line(465, (i - 90) * 0.0036, i % 10 ? 5 : 17))
    .join('');
const grooves = range(410)
    .map((i) => {
        const length = 20 + Math.round(129 * Math.cos(i * 83.781) ** 4);
        return line(517, (i - 205) * 0.0015, length);
    })
    .join('');
const haze = range(320)
    .map((i) => {
        const theta = (i - 160) * 0.00195;
        const end = lanes[(i * 3 + Math.floor(i / 17)) % 4].y;
        return (
            cable([0, Math.round(half + 178 * Math.sin(i * 0.032))], point(514, theta)) +
            cable(point(695, theta), [950, Math.round(end + 16 * Math.cos(i * 101.91))], 0.69)
        );
    })
    .join('');

export const Signal = memo(function Signal({
    lane,
    active = false,
    source = half,
}: {
    lane: number;
    active?: boolean;
    source?: number;
}) {
    const id = useId();
    return (
        <svg
            className={`signal ${active ? 'transmitting' : ''}`}
            viewBox="0 0 950 296"
            preserveAspectRatio="none"
            aria-hidden="true"
        >
            <defs>
                <linearGradient id={id} color="var(--color-accent)">
                    <stop stopColor="currentColor" stopOpacity=".33" />
                    <stop offset="1" stopColor="currentColor" stopOpacity=".055" />
                </linearGradient>
            </defs>
            <path d={haze} stroke="#c1d9e8" strokeOpacity=".095" strokeWidth=".7" />
            <path d={scale} stroke="#a2aab0" strokeOpacity=".55" />
            <path d={grooves} stroke="#b1babd" strokeOpacity=".28" strokeWidth=".75" />
            <path d={[466, 499, 504, 513, 694, 701, 716].map(arc).join('')} stroke="#76818b" strokeOpacity=".52" />
            <path d={arc(711)} stroke="#99a3ae" strokeDasharray="1 3" strokeWidth="5" />
            {lanes.map(({ text, angle, y, band, fibre, bar }, i) => {
                const origin = i === lane ? source : half + (i - 1.5) * 16;
                const core = fibre(0, origin);
                const wires = range(19)
                    .map((n) => fibre(n - 9, origin))
                    .join('');
                return (
                    <g key={text} className={i === lane ? 'hot' : ''}>
                        <path
                            d={band}
                            fill={i === lane ? `url(#${id})` : '#101315'}
                            fillOpacity=".95"
                            stroke="currentColor"
                            strokeOpacity=".3"
                        />
                        <path d={wires} strokeWidth=".75" stroke="currentColor" opacity={i === lane ? 0.84 : 0.31} />
                        <path d={core} stroke="currentColor" strokeWidth="1.2" />
                        <path d={bar} strokeWidth="4" stroke="currentColor" />
                        <circle
                            cx={point(513, angle)[0]}
                            cy={point(513, angle)[1]}
                            r="4"
                            fill="#080a0b"
                            stroke="currentColor"
                            strokeWidth="2"
                        />
                        <text transform={`translate(${at(537, angle)}) rotate(${(angle * 180) / Math.PI})`} dy="5">
                            {text}
                        </text>
                        <path d={`M948 ${y - 8}v16`} strokeWidth="4" stroke="currentColor" />
                        {i === lane && (
                            <path className="packet" strokeWidth="2" stroke="#ffe0bf" pathLength="100" d={core} />
                        )}
                    </g>
                );
            })}
        </svg>
    );
});
