export type Port = { index: number; x: number; online: boolean; selected: boolean };
export type RootState = { ports?: Port[]; online?: boolean; lane: number; active?: boolean };

const cool = '#66dbff';
const gold = '#ffb061';
const tau = 2 * Math.PI;

// Share the sampled curve between the glow, fibres and packets. Measuring
// SVG paths during a horizontal scroll stalls the system list.
function root(x: number, y: number, radius: number, index: number) {
    const bend = Math.sin(index * 3.8 + 1.2) * Math.min(20, Math.abs(y) * 0.18);
    const spread = Math.min(1, Math.abs(x / y) / 3);
    const points = [{ x: 0, y: 0 }];
    const path = new Path2D();
    path.moveTo(0, 0);
    function curve(ax: number, ay: number, bx: number, by: number, endX: number, endY: number) {
        const start = points.at(-1)!;
        const count = Math.ceil(Math.hypot(endX - start.x, endY - start.y) / 5);
        for (let i = 1; i <= count; i++) {
            const t = i / count;
            const u = 1 - t;
            const a = 3 * u * u * t;
            const b = 3 * u * t * t;
            const px = u ** 3 * start.x + a * ax + b * bx + t ** 3 * endX;
            const py = u ** 3 * start.y + a * ay + b * by + t ** 3 * endY;
            path.lineTo(px, py);
            points.push({ x: px, y: py });
        }
    }
    curve(x * 0.17 + bend, y * (0.46 - spread * 0.3), x * 0.26 - bend, y * (0.33 - spread * 0.15), x * 0.43, y * 0.44);
    curve(x * 0.6 + bend, y * (0.55 + spread * 0.15), x * 0.66 + bend, y * 0.74, x * 0.79, y * 0.73);
    curve(x * 0.93, y * 0.72, x, y * 0.81, x, y);
    const steps = points.length - 1;
    const fibres = Array.from({ length: 19 }, () => new Path2D());
    for (let j = 1; j < steps; j++) {
        const distance = j * 5;
        if (distance < radius) continue;
        const p = points[j];
        const dx = points[j + 1].x - points[j - 1].x;
        const dy = points[j + 1].y - points[j - 1].y;
        const length = Math.hypot(dx, dy);
        const t = j / steps;
        const taper = Math.min(1, (distance - radius) / 30, ((steps - j) * 5) / 44);
        const width = taper * radius * (0.46 - 0.16 * t) * (1 + 0.3 * Math.sin(t * 19 + index));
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
        path.arc(x, y, r, 0, tau);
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
    width: number,
    height: number,
    { ports, online = true, lane, active }: RootState,
) {
    const scale = Math.min(2, window.devicePixelRatio);
    // Draw the fixed layer directly into the cache. Only the particles and
    // moving dashes need to be painted again between layout or state changes.
    const still = document.createElement('canvas');
    still.width = Math.round(width * scale);
    still.height = Math.round(height * scale);
    if (screen.canvas.width !== still.width) screen.canvas.width = still.width;
    if (screen.canvas.height !== still.height) screen.canvas.height = still.height;
    const ctx = still.getContext('2d')!;
    ctx.setTransform(scale, 0, 0, scale, still.width / 2, still.height / 2);
    const { stroke, ring, light } = brushes(ctx);
    const radius = Math.min(42, height * 0.14);
    const socket = height / 2 - 10;
    const cold = particle('#19caff');
    const hot = particle('#ff5008');
    let seed = 1985;
    const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;

    ctx.fillStyle = '#040809';
    ctx.fillRect(-width / 2, -height / 2, width, height);
    light(cold, 0, 0, height, 0.16, width * 0.48);
    ctx.fillStyle = cool;
    for (let x = 0; x < width; x += 12) {
        for (let y = 0; y < height; y += 12) {
            ctx.globalAlpha = 0.06 + random() ** 7 * 0.24;
            ctx.fillRect(x - width / 2, y - height / 2, 1, 1);
        }
    }

    const outlets = Array.from({ length: 4 }, (_, i) => ((i + 0.5) * width) / 4);
    const hosts = ports ?? outlets.map((x, index) => ({ index, x, online: true, selected: index === 0 }));
    const streams = [
        ...hosts.map((host) => ({ ...host, side: -1 })),
        ...outlets.map((x, i) => ({ x, online, selected: lane === i, side: 1, index: outlets.length + i })),
    ].map(({ x, side, online, selected, index }) => ({
        ...root(x - width / 2, side * socket, radius, index),
        index,
        side,
        online,
        lit: selected && online,
    }));

    // Draw the illuminated path last so it stays legible where the fibres converge.
    streams.sort((a, b) => Number(a.lit) - Number(b.lit));
    for (const { path, fibres, points, side, online, lit } of streams) {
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
        const { x, y } = points.at(-1)!;
        path.lineTo(x, y + side * 10);
        stroke(path, color, lit ? 1.7 : 1, power);
        light(lit ? hot : cold, x, y, 22, power);
        ctx.globalCompositeOperation = 'source-over';
        ring(x, y, 5, color, power, '#040d13');
        if (online) ring(x, y, 1.8, color, 1, lit ? '#fffbd0' : cool);
    }

    ctx.save();
    ctx.scale(radius / 35, radius / 35);
    light(hot, 0, 0, 99, 0.72);
    ring(0, 0, 35, gold, 0.94, '#050b10');
    ring(0, 0, 38, '#ff5325', 0.72);
    const ticks = new Path2D();
    for (let i = 0; i < 96; i++) {
        const x = Math.cos((i * tau) / 96);
        const y = Math.sin((i * tau) / 96);
        const r = i % 12 === 0 ? 51 : i % 3 === 0 ? 45 : 42;
        ticks.moveTo(x * 40, y * 40);
        ticks.lineTo(x * r, y * r);
    }
    stroke(ticks, gold, 1, 0.72);
    const crystal = new Path2D('M0 -29 24 0 0 29 -24 0Z');
    ctx.save();
    ctx.clip(crystal);
    ctx.fillStyle = '#b82b08';
    ctx.fill(crystal);
    for (let i = 0; i < 32; i++) {
        ctx.rotate(tau / 32);
        ctx.globalAlpha = 0.1 + random() ** 2 * 0.65;
        ctx.fillStyle = i % 2 ? '#380a03' : gold;
        ctx.fill(new Path2D(`M0 0L45 ${random() * 54 - 27} 45 0Z`));
    }
    ctx.restore();
    stroke(crystal, gold, 1.5, 1);
    stroke(new Path2D('M0 -18 15 0 0 18 -15 0Z'), '#fff0bb', 1.3, 1);
    light(hot, 0, 0, 37, 1);
    ctx.restore();

    const overlay = brushes(screen);
    screen.setTransform(scale, 0, 0, scale, still.width / 2, still.height / 2);
    const inbound = streams.find((s) => s.lit && s.side < 0)?.points ?? [];
    const outbound = streams.find((s) => s.lit && s.side > 0)?.points ?? [];
    const route = [...inbound.toReversed(), ...outbound.slice(inbound.length ? 1 : 0)];
    const stars = Array.from({ length: Math.round((width * height) / 1400) }, () => ({
        x: (random() - 0.5) * width,
        y: (random() - 0.5) * height,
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
        streams.forEach(({ online, fibres, side, lit, index }) => {
            if (!online) return;
            for (const j of [2, 6, 9, 12, 16]) {
                screen.lineDashOffset = index * 43 + j * 7 - side * time * (lit ? 100 + j * 4 : 30 + j);
                overlay.stroke(fibres[j], lit ? '#ffde8a' : cool, j === 9 ? 2 : 1.3, lit ? 1 : 0.76);
            }
        });
        screen.setLineDash([]);
        const phase = ((time / (active ? 2.8 : 4.2) + 0.21) % 1) * 1.15;
        const head = phase * (route.length - 1);
        const arrival = inbound.length ? (head - inbound.length + 1) / route.length : 0;
        if (arrival > 0 && arrival < 0.28) {
            const age = arrival / 0.28;
            screen.setLineDash([1, 3, 6, 4]);
            overlay.ring(0, 0, radius * (1.3 + 4 * age * (2 - age)), gold, (1 - age) ** 2 * 0.7);
        }
        overlay.light(hot, 0, 0, 10, 0.7, radius * 2.8);
        overlay.light(hot, 0, 0, 2, 1, radius * 4.2);
        sparks.forEach((p, i) => {
            const age = (time / p.life + i * 0.61) % 1;
            const t = p.start + age * 0.2;
            if (t <= 0 || t >= 1) return;
            const j = Math.floor(t * (route.length - 1));
            const { x, y } = route[j];
            if (Math.hypot(x, y) < radius + 5) return;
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
