export type RootState = {
    source?: number;
    horizontal?: boolean;
    online?: boolean;
    lane: number;
    active?: boolean;
    count?: number;
};

const cool = '#66dbff';
const gold = '#ffb061';
const inset = 10;

// Share the sampled curve between the glow, fibres and packets. Measuring
// SVG paths during a scroll stalls the system list.
function root(sourceX: number, width: number, height: number, index: number, horizontal: boolean, count: number) {
    const dx = ((index + 0.5) * width) / count - sourceX;
    const dy = height - 2 * inset;
    const distance = Math.hypot(dx, dy);
    const steps = Math.ceil(distance / 5);
    // Longer branches turn outwards earlier so the paths fan out even
    // when the selected machine is at the far end of the list.
    const reach = Math.abs(dx) / width;
    const startX = horizontal ? 0.21 : 0.02 + 0.52 * reach;
    const startY = horizontal ? 0.14 - 0.075 * reach : 0.56 - 0.64 * reach ** 2;
    const endY = horizontal ? 0.5 : 0.74 - 0.26 * reach ** 2;
    const points = [];
    const path = new Path2D();
    for (let i = 0; i <= steps; i++) {
        const t = i / steps;
        const u = 1 - t;
        const a = 3 * u * u * t;
        const b = 3 * u * t * t;
        const bend = Math.sin(t * 13 + index * 3.8) * (4 * t * u) ** 2 * Math.min(14, height * 0.045);
        const x = sourceX + dx * (a * startX + b + t ** 3) - (dy * bend) / distance;
        const y = inset + dy * (a * startY + b * endY + t ** 3) + (dx * bend) / distance;
        path.lineTo(x, y);
        points.push({ x, y });
    }
    const fibres = Array.from({ length: 19 }, () => new Path2D());
    for (let j = 1; j < steps; j++) {
        const p = points[j];
        const dx = points[j + 1].x - points[j - 1].x;
        const dy = points[j + 1].y - points[j - 1].y;
        const length = Math.hypot(dx, dy);
        const t = j / steps;
        const taper = Math.min(1, t * 9, j / 8, (steps - j) / 10);
        const width = taper * Math.min(42, height * 0.14) * (0.46 - 0.16 * t) * (1 + 0.3 * Math.sin(t * 19 + index));
        fibres.forEach((fibre, i) => {
            const v = (i - 9) / 9;
            const twist = 0.65 + 0.55 * Math.cos(t * (17 + v * 3) + index + 3 * v);
            const offset = (width * v * (twist + 0.19 * Math.sin(t * 23 + i))) / length;
            fibre.lineTo(p.x - dy * offset, p.y + dx * offset);
        });
    }
    return { points, fibres, path };
}

function particle(color: string) {
    const image = document.createElement('canvas');
    image.width = image.height = 32;
    const pen = image.getContext('2d')!;
    const light = pen.createRadialGradient(16, 16, 0, 16, 16, 16);
    light.addColorStop(0, '#ffffff');
    light.addColorStop(0.13, color);
    light.addColorStop(0.34, color + '54');
    light.addColorStop(1, color + '00');
    pen.fillStyle = light;
    pen.fillRect(0, 0, 32, 32);
    return image;
}

function brushes(ctx: CanvasRenderingContext2D) {
    function stroke(path: Path2D, color: string, size: number, opacity: number) {
        ctx.strokeStyle = color;
        ctx.lineWidth = size;
        ctx.globalAlpha = opacity;
        ctx.stroke(path);
    }

    function ring(x: number, y: number, r: number, color: string, opacity: number, fill?: string) {
        const path = new Path2D();
        path.arc(x, y, r, 0, Math.PI * 2);
        if (fill) {
            ctx.globalAlpha = 1;
            ctx.fillStyle = fill;
            ctx.fill(path);
        }
        stroke(path, color, 1, opacity);
    }

    function light(image: HTMLCanvasElement, x: number, y: number, r: number, opacity: number, length = r) {
        if (opacity < 0.03) return;
        ctx.globalAlpha = opacity;
        ctx.drawImage(image, x - length, y - r, length * 2, r * 2);
    }

    return { stroke, ring, light };
}

export function drawRoots(
    screen: CanvasRenderingContext2D,
    screenWidth: number,
    screenHeight: number,
    { source, horizontal = false, online = true, lane, active, count = 4 }: RootState,
) {
    // Work in the same top-to-bottom coordinates for both layouts. Transpose
    // both layers when the machine list and the destinations flank the canvas.
    const width = horizontal ? screenHeight : screenWidth;
    const height = horizontal ? screenWidth : screenHeight;
    const sourceX = source ?? width / 2;
    const scale = Math.min(2, window.devicePixelRatio);
    // Draw the fixed layer directly into the cache. Only the particles and
    // moving dashes need to be painted again between layout or state changes.
    const still = document.createElement('canvas');
    still.width = Math.round(screenWidth * scale);
    still.height = Math.round(screenHeight * scale);
    if (screen.canvas.width !== still.width) screen.canvas.width = still.width;
    if (screen.canvas.height !== still.height) screen.canvas.height = still.height;
    const ctx = still.getContext('2d')!;
    for (const layer of [ctx, screen]) {
        if (horizontal) layer.setTransform(0, scale, scale, 0, 0, 0);
        else layer.setTransform(scale, 0, 0, scale, 0, 0);
    }
    const { stroke, ring, light } = brushes(ctx);
    const cold = particle('#19caff');
    const hot = particle('#ff5008');
    let seed = 1985;
    const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;

    ctx.fillStyle = '#040809';
    ctx.fillRect(0, 0, width, height);
    light(cold, width / 2, height * 0.65, height, 0.12, width * 0.66);
    ctx.fillStyle = cool;
    for (let x = 0; x < width; x += 12) {
        for (let y = 0; y < height; y += 12) {
            ctx.globalAlpha = 0.06 + random() ** 7 * 0.24;
            ctx.fillRect(x, y, 1, 1);
        }
    }

    const streams = Array.from({ length: count }, (_, index) => ({
        ...root(sourceX, width, height, index, horizontal, count),
        index,
        lit: online && lane === index,
    }));
    const route = streams.find((s) => s.lit)?.points ?? [];

    function socket(x: number, y: number, edge: number, lit: boolean) {
        const color = lit ? gold : online ? cool : '#7394a1';
        const pin = new Path2D();
        pin.moveTo(x, edge);
        pin.lineTo(x, y);
        stroke(pin, color, lit ? 2 : 1, online ? 1 : 0.4);
        light(lit ? hot : cold, x, y, 24, online ? 0.9 : 0.12);
        ring(x, y, 5, color, online ? 1 : 0.55, '#040d13');
        if (online) ring(x, y, 1.8, color, 1, lit ? '#fffbd0' : cool);
    }

    // Draw the illuminated path last so it stays legible at the source.
    streams.sort((a, b) => Number(a.lit) - Number(b.lit));
    for (const { path, fibres, points, lit } of streams) {
        const color = lit ? gold : online ? cool : '#7394a1';
        const halo = lit ? '#fc3005' : '#016dae';
        const power = lit ? 1 : online ? 0.6 : 0.13;
        if (lit) stroke(path, '#100805', 13, 0.88);
        ctx.globalCompositeOperation = 'lighter';
        stroke(path, halo, 26, 0.08 * power);
        stroke(path, halo, 13, 0.19 * power);
        stroke(path, halo, 6, 0.33 * power);
        fibres.forEach((fibre, i) => {
            if (!lit && i % 3 !== 0) return;
            const strength = power * (1 - Math.abs(i - 9) * 0.04);
            if (i % 3 === 0) {
                stroke(fibre, halo, 3.4, strength * 0.3);
                ctx.setLineDash([2, 4, 13, 9, 3, 3, 5, 16]);
                ctx.lineDashOffset = i * 19;
            }
            stroke(fibre, color, i % 3 ? 0.55 : 1.2, strength * (i % 3 ? 0.55 : 0.84));
            ctx.setLineDash([]);
        });
        stroke(path, color, lit ? 1.7 : 1, power);
        ctx.globalCompositeOperation = 'source-over';
        const { x, y } = points.at(-1)!;
        socket(x, y, height, lit);
    }
    socket(sourceX, inset, 0, route.length > 0);

    const overlay = brushes(screen);
    const stars = Array.from({ length: Math.round((width * height) / 1400) }, () => ({
        x: random() * width,
        y: random() * height,
        r: 3 + random() ** 4 * 10,
        life: 3 + random() * 6,
    }));
    const sparks = Array.from({ length: route.length * 2 }, () => ({
        start: random() * 1.2 - 0.2,
        drift: (random() - 0.5) * 43,
        r: 3 + random() ** 3 * 7,
        life: 0.6 + random() * 1.2,
    }));

    return (time: number) => {
        screen.save();
        screen.resetTransform();
        screen.globalAlpha = 1;
        screen.drawImage(still, 0, 0);
        screen.restore();
        screen.save();
        screen.globalCompositeOperation = 'lighter';
        stars.forEach((p, i) => {
            const age = (time / p.life + i * 0.61) % 1;
            overlay.light(cold, p.x, p.y + (0.5 - age) * 44, p.r, Math.sin(age * Math.PI) ** 2 * 0.65);
        });
        screen.setLineDash([16, 4, 4, 4, 2, 79, 6, 7, 3, 58]);
        streams.forEach(({ fibres, lit, index }) => {
            if (!online) return;
            for (const j of [2, 6, 9, 12, 16]) {
                screen.lineDashOffset = index * 43 + j * 7 - time * (lit ? 100 + j * 4 : 30 + j);
                overlay.stroke(fibres[j], lit ? '#ffde8a' : cool, j === 9 ? 2 : 1.3, lit ? 1 : 0.76);
            }
        });
        screen.setLineDash([]);
        const phase = ((time / (active ? 2.8 : 4.2) + 0.21) % 1) * 1.15;
        const head = phase * (route.length - 1);
        if (phase > 1 && route.length) {
            const age = (phase - 1) / 0.15;
            const { x, y } = route.at(-1)!;
            screen.setLineDash([1, 3, 6, 4]);
            overlay.ring(x, y, 8 + 46 * age * (2 - age), gold, (1 - age) ** 2 * 0.7);
            overlay.light(hot, x, y, 12, 1 - age, 62);
        }
        sparks.forEach((p, i) => {
            const age = (time / p.life + i * 0.61) % 1;
            const t = p.start + age * 0.2;
            if (t <= 0 || t >= 1) return;
            const j = Math.floor(t * (route.length - 1));
            const { x, y } = route[j];
            const heat = Math.max(0, 1 - Math.abs(phase - t) * 7);
            screen.save();
            screen.translate(x, y);
            screen.rotate(Math.atan2(route[j + 1].y - y, route[j + 1].x - x));
            overlay.light(
                hot,
                0,
                p.drift * (0.25 + age) * (0.7 + heat),
                p.r,
                Math.sin(age * Math.PI) ** 2,
                p.r * (1.3 + heat * 2.4),
            );
            screen.restore();
        });
        screen.restore();

        if (head < 0 || head >= route.length - 1) return;
        const j = Math.floor(head);
        const from = route[j];
        const to = route[j + 1];
        const x = from.x + (to.x - from.x) * (head - j);
        const y = from.y + (to.y - from.y) * (head - j);
        overlay.light(hot, x, y, 44, 0.85);
        screen.save();
        screen.translate(x, y);
        screen.rotate(Math.PI / 4);
        screen.globalAlpha = 1;
        screen.fillStyle = '#ffdf77';
        screen.strokeStyle = '#fff08e';
        screen.lineWidth = 1.4;
        screen.strokeRect(-5, -5, 10, 10);
        screen.fillRect(-3, -3, 6, 6);
        screen.restore();
    };
}
