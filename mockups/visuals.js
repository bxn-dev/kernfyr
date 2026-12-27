// Engrave once per design and layout. A selection only repaints the two active cables.
window.createTree = function (design, stacked) {
    const canvas = document.querySelector('canvas');
    const width = stacked ? 1200 : 1600;
    if (canvas.width !== width) canvas.width = width;
    const ctx = canvas.getContext('2d');
    ctx.setTransform(2, 0, 0, 2, width / 2, 400);
    ctx.clearRect(-400, -200, 800, 400);
    ctx.lineJoin = ctx.lineCap = 'round';

    // Keep the wood grain and sparks in place when changing the highlighted route.
    let seed = 1985;
    const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
    const spread = (amount) => (random() * 2 - 1) * amount;
    const tau = Math.PI * 2;
    const fire = '#ff5325';
    const gold = '#ffb061';
    const ice = '#add8dd';
    const energy = design === 'eisrune' ? '#168aff' : fire;
    const spark = design === 'eisrune' ? '#93faff' : '#ffde8a';
    const layers = [];
    let sky;

    function stroke(path, color, width = 1, opacity = 1) {
        ctx.strokeStyle = color;
        ctx.lineWidth = width;
        ctx.globalAlpha = opacity;
        ctx.stroke(typeof path === 'string' ? new Path2D(path) : path);
    }

    function disc(x, y, radius, color, opacity = 1) {
        ctx.beginPath();
        ctx.arc(x, y, radius, 0, tau);
        ctx.fillStyle = color;
        ctx.globalAlpha = opacity;
        ctx.fill();
    }

    function glow(x, y, radius, color, opacity) {
        const light = ctx.createRadialGradient(x, y, 0, x, y, radius);
        light.addColorStop(0, color);
        light.addColorStop(0.4, color + '53');
        light.addColorStop(1, color + '00');
        disc(x, y, radius, light, opacity);
    }

    function stars(color) {
        for (let i = 0; i < 820; i++) {
            const x = spread(390),
                y = spread(198);
            const size = random() ** 3;
            if (size > 0.94) glow(x, y, 6, color, 0.26);
            disc(x, y, 0.35 + size * 0.85, color, 0.12 + size * 0.5);
        }
    }

    function ring(radius, color, width, opacity, from = 0, to = tau) {
        ctx.beginPath();
        ctx.arc(0, 0, radius, from, to);
        ctx.lineWidth = width;
        ctx.strokeStyle = color;
        ctx.globalAlpha = opacity;
        ctx.stroke();
    }

    function ticks(radius, count) {
        const path = new Path2D();
        for (let i = 0; i < count; i++) {
            const length = i % 12 === 0 ? 11 : i % 3 === 0 ? 5 : 2;
            const x = Math.cos((i * tau) / count);
            const y = Math.sin((i * tau) / count);
            path.moveTo(x * radius, y * radius);
            path.lineTo(x * (radius + length), y * (radius + length));
        }
        return path;
    }

    // Keep the engraving above and below each set of cables in its original drawing order.
    function snapshot() {
        const image = document.createElement('canvas');
        image.width = width;
        image.height = canvas.height;
        image.getContext('2d').drawImage(canvas, 0, 0);
        ctx.clearRect(-400, -200, 800, 400);
        return () => {
            ctx.globalAlpha = 1;
            ctx.drawImage(image, -width / 4, -200, width / 2, 400);
        };
    }

    // Follow the same mirrored paths as the cables. Only the ice rune has sharp corners.
    function sample(path) {
        const guide = document.createElementNS('http://www.w3.org/2000/svg', 'path');
        guide.setAttribute('d', path);
        const length = guide.getTotalLength();
        const steps = Math.ceil(length / (design === 'eisrune' ? 1 : 5));
        const matrix = ctx.getTransform();
        return Array.from({ length: steps + 1 }, (_, i) => {
            const point = matrix.transformPoint(guide.getPointAtLength((length * i) / steps));
            return { x: (point.x - width / 2) / 2, y: (point.y - 400) / 2 };
        });
    }

    // Narrow screens put hosts above the tree and destinations below it.
    function routes(draw) {
        function cable(direction, index, line) {
            ctx.save();
            if (stacked) ctx.transform(0, direction, 1, 0, 0, 0);
            else ctx.scale(direction, 1);
            // The ring's inner ribbons are drawn after its outer cables.
            draw(index * 100 - 150, line ? (path) => line.unshift(...sample(path)) : null, direction);
            ctx.restore();
        }
        for (const side of [-1, 1]) {
            for (let i = 0; i < 4; i++) cable(side, i);
        }
        layers.push(snapshot(), (host, area, inbound, outbound) => {
            cable(-1, host, inbound);
            cable(1, area, outbound);
        });
    }

    function strands(curve, active, color) {
        if (active) {
            active(curve(-0.15));
            stroke(curve(0), fire, 19, 0.07);
            stroke(curve(0), fire, 9, 0.18);
        }
        for (let i = -10; i <= 10; i++) {
            const t = i * 0.1;
            stroke(curve(t), active ? fire : color, 0.9, (active ? 0.9 : 0.32) * (1 - 0.68 * Math.abs(t)));
        }
        stroke(curve(-0.15), active ? '#ffdb91' : color, 0.95, active ? 1 : 0.65);
    }

    function weltesche() {
        const branches = [];
        const buds = [];
        glow(0, -40, 293, '#d0632e', 0.13);
        stars('#ffa951');
        ring(161, gold, 0.7, 0.37);
        ring(165, gold, 0.5, 0.28);
        stroke(ticks(167, 240), gold, 0.7, 0.43);
        ring(185, gold, 0.6, 0.18);

        routes((y, active) => {
            const v = Math.sign(y);
            if (stacked) {
                strands(
                    (t) => `M0 0 C75 ${v * 12 + t * 40} 118 ${y * 1.5 - t * 24} 200 ${y * 1.5 + t * 5}`,
                    active,
                    '#c6b7a5',
                );
                return;
            }
            strands(
                (t) => `M0 0 C${-20 + 30 * t} ${v * 46} 74 ${y * 0.29 + t * 31} 139 ${y * 0.54 + t * 13}
                S260 ${y + t * 22} 400 ${y + t * 5}`,
                active,
                '#c6b7a5',
            );
        });

        function twig(x, y, angle, length, depth, root) {
            const endX = x + length * Math.cos(angle);
            const endY = y + length * Math.sin(angle);
            const bend = spread(length * 0.38);
            const path = `M${x} ${y} q${(endX - x) * 0.55 + bend} ${(endY - y) * 0.5 - bend} ${endX - x} ${endY - y}`;
            stroke(path, root ? '#be6442' : '#f9944e', 0.45 + depth ** 2 * 0.085, 0.32 + random() * 0.42);
            stroke(path, '#ffd58d', 0.5, 0.28);
            if (!depth || endY > 182) {
                if (!root && random() < 0.25) {
                    glow(endX, endY, 8, fire, 0.32);
                    disc(endX, endY, 0.5 + random(), gold, 0.88);
                    if (Math.sin(endX + endY) > 0.7) buds.push([Math.sign(ctx.getTransform().a) * endX, -endY]);
                }
                return;
            }
            const next = angle * 0.72 + 0.15 + spread(0.4);
            twig(endX, endY, next, length * 0.73, depth - 1, root);
            twig(endX, endY, next + (random() < 0.5 ? -0.83 : 0.83), length * 0.58, depth - 1, root);
        }

        // The crown spreads early, the roots fan out below a braided trunk.
        const crown = [
            [126, 46, 0.08, 48],
            [109, 65, 0.31, 51],
            [88, 82, 0.56, 49],
            [61, 93, 0.69, 46],
            [41, 106, 0.99, 38],
            [16, 110, 1.27, 35],
            [5, 124, 1.55, 27],
        ];
        const roots = [
            [113, 83, 0.25, 45],
            [91, 94, 0.42, 43],
            [58, 103, 0.58, 44],
            [32, 113, 0.82, 41],
            [12, 118, 1.38, 35],
        ];
        for (const side of [-1, 1]) {
            for (const vertical of [-1, 1]) {
                const root = vertical === 1;
                ctx.save();
                ctx.scale(side, vertical);
                for (const [x, y, angle, length] of root ? roots : crown) {
                    const endX = x + spread(9),
                        endY = y + spread(8);
                    const fork = (root ? 59 : 31) + spread(8);
                    const twist = side * vertical * 17 + spread(13);
                    const path = (t) => `M${t * 7 + twist * 0.42} 0
                        C${twist + t * 10} ${fork * 0.55} ${-twist + t * 11} ${fork * 0.65} ${12 + t * 8} ${fork}
                        S${endX * 0.55 + t * 23} ${endY - t * 11} ${endX} ${endY}`;
                    branches.push({ path: new Path2D(path(0)), transform: ctx.getTransform(), root });
                    stroke(path(0), '#170b08', 8);
                    for (let i = 0; i < 16; i++) {
                        stroke(path(spread(1)), i % 4 ? '#cf6f3a' : '#ffcc80', 0.45 + random(), 0.25 + random() * 0.52);
                    }
                    twig(endX, endY, angle + spread(0.24), length, 6, root);
                }
                ctx.restore();
            }
        }
        glow(0, 0, 62, fire, 0.45);
        stroke('M0 -16 10 0 0 16 -10 0Z', '#2a140d', 5);
        stroke('M0 -16 10 0 0 16 -10 0Z', gold, 1.5);
        glow(0, 0, 14, fire, 0.94);
        stroke('M0 -6 3 0 0 6 -3 0Z', '#ffe4a0', 2.5);

        const embers = Array.from({ length: 68 }, () => ({
            x: spread(305),
            y: spread(180) + 60,
            life: 3 + random() * 5,
            size: 0.6 + random() * 1.1,
        }));
        return (time) => {
            // Sap climbs from the roots into the crown. Each branch has its own rhythm.
            ctx.save();
            ctx.setLineDash([17, 246]);
            branches.forEach(({ path, transform, root }, i) => {
                ctx.setTransform(transform);
                ctx.lineDashOffset = (root ? 1 : -1) * time * (48 + (i % 5) * 6) + i * 73;
                stroke(path, gold, 3.5, 0.23);
                stroke(path, '#ffe6ad', 1, 0.95);
            });
            ctx.restore();
            buds.forEach(([x, y], i) => {
                const light = (0.5 + 0.5 * Math.sin(i * 7 + time * 2.4)) ** 4;
                if (light < 0.05) return;
                glow(x, y, 13, fire, light * 0.68);
                disc(x, y, 1.6, '#fff0bd', light);
            });
            embers.forEach((ember, i) => {
                const age = (time / ember.life + i * 0.63) % 1;
                const x = ember.x + 10 * Math.sin(age * 5 + i) + 16 * age;
                const y = ember.y - 118 * age;
                const light = Math.sin(age * Math.PI) ** 2;
                glow(x, y, ember.size * 6, fire, light * 0.72);
                disc(x, y, ember.size, spark, light);
            });
        };
    }

    function wurzelstrom() {
        const streams = [];
        const rings = [];
        glow(0, 0, 290, '#51798b', 0.18);
        stars('#b4c6bc');

        // A horizontal trunk: fine roots on both ends, growth rings around a knot.
        function root(x, y, angle, length, depth) {
            const dx = length * Math.cos(angle),
                dy = length * Math.sin(angle);
            const curl = spread(length * 0.55);
            for (let i = -depth; i <= depth; i++) {
                stroke(
                    `M${x} ${y + i * 0.7} c${dx * 0.35} ${dy * 0.2 + curl}
                    ${dx * 0.6} ${dy * 0.9 - curl * 0.4 - i} ${dx} ${dy - i * 0.7}`,
                    ice,
                    0.65,
                    0.21 + random() * 0.28,
                );
            }
            if (depth === 0) return;
            root(x + dx, y + dy, angle * 0.42 + spread(0.58), length * 0.76, depth - 1);
            root(x + dx, y + dy, angle + spread(1.2), length * 0.47, depth - 1);
        }

        for (const side of [-1, 1]) {
            for (const vertical of [-1, 1]) {
                ctx.save();
                if (stacked) ctx.transform(0, side * 0.55, vertical * 1.3, 0, 0, 0);
                else ctx.scale(side, vertical);
                for (const [x, y, angle, length] of [
                    [0, 46, 0.22, 126],
                    [36, 34, 1, 75],
                    [85, 24, 0.93, 92],
                    [136, 35, 0.9, 64],
                    [164, 50, 0.42, 75],
                    [180, 39, -0.22, 66],
                    [205, 91, -0.31, 74],
                    [245, 113, 0.6, 73],
                    [282, 64, 0.1, 48],
                ]) {
                    root(x, y, angle + spread(0.22), length, 4);
                }
                ctx.restore();
            }
        }

        routes((y, active, side) => {
            ctx.save();
            if (stacked) ctx.scale(0.5, 1.5);
            const v = Math.sign(y);
            const outer = Math.abs(y) === 150;
            const weave = side * v * 13;
            const arch = outer ? 55 : 36;
            const end = (t, bend = 0, sway = 0) => `S${outer ? 193 : 184} ${y * 0.72 + weave + t * 16 + bend}
                253 ${y * 0.76 + weave * 0.6 + t * 14 + sway} S307 ${y - weave * 0.6 + t * 15 - sway} 400 ${y + t * 6}`;
            const channel = (
                t,
                bend,
                sway = 0,
            ) => `M0 ${v * (arch + t * 8)} C56 ${v * (arch + t * 7)} 63 ${v * (8 + t * 14) + sway}
                119 ${v * (30 + weave * 0.5 + t * 10) - sway} ${end(t, bend, sway)}`;
            if (!active) {
                for (let i = 0; i < 50; i++) {
                    if (i % 5 === 0) continue;
                    const t = (i - 25) * 0.09;
                    const path = channel(t, 32 * Math.sin(i * 17 + side * y));
                    stroke(path, i % 4 ? ice : '#faf2dd', 0.7, 0.19 + 0.12 * Math.cos(i * 13 + y));
                }
                streams.push({ channel, side, y, transform: ctx.getTransform() });
            }
            strands(
                (t) => `M0 ${t * 3} C41 ${t * 3} 63 ${v * 8 + t * 14}
                119 ${v * (30 + weave * 0.5) + t * 10} ${end(t)}`,
                active,
                ice,
            );
            ctx.restore();
        });

        ctx.save();
        if (stacked) ctx.rotate(Math.PI / 2);
        for (let i = 35; i > 0; i--) {
            const radius = i * 0.89;
            let grain = '';
            for (let n = 0; n <= 120; n++) {
                const a = (n * tau) / 120;
                const wobble = 1 + 0.055 * Math.sin(5 * a + radius * 0.17) + 0.08 * Math.cos(3 * a - radius * 0.22);
                const x = Math.cos(a) * radius * (1.42 + Math.cos(a) ** 6) * wobble;
                const y = Math.sin(a) * radius * wobble;
                grain += `${n ? 'L' : 'M'}${x} ${y}`;
            }
            const ring = new Path2D(grain);
            rings.unshift(ring);
            stroke(ring, i % 3 ? gold : fire, 0.7, 0.25 + random() * 0.4);
        }
        glow(0, 0, 80, fire, 0.46);
        glow(0, 0, 24, fire, 0.78);
        stroke('M-16 0 0 -7 16 0 0 7Z', '#ffbd6b', 1.4);
        disc(0, 0, 3.5, '#fff3bb');
        ctx.restore();

        return (time) => {
            ctx.save();
            for (const { channel, side, y, transform } of streams) {
                ctx.setTransform(transform);
                for (let i = 0; i < 10; i++) {
                    const phase = side * time * 1.55 + i * 0.47 + y;
                    const bend = 35 * Math.sin(phase);
                    const sway = 14 * Math.cos(phase + side * 0.7);
                    stroke(channel((i - 5) * 0.42, bend, sway), ice, 0.8, 0.28 + 0.16 * Math.cos(phase));
                }
            }
            ctx.restore();
            ctx.save();
            if (stacked) ctx.rotate(Math.PI / 2);
            rings.forEach((ring, i) => {
                const light = (0.5 + 0.5 * Math.cos(time * 3 - i * 0.32)) ** 5;
                if (light > 0.05) stroke(ring, gold, 1, light * (1 - i / rings.length) * 0.86);
            });
            ctx.restore();
        };
    }

    function weltenring() {
        const brass = '#cf9f63';
        const shadow = '#100f0d';
        const rim = 165;
        const metal = ctx.createLinearGradient(-86, -135, 95, 110);
        for (const [stop, tone] of [
            [0, '#9b663a'],
            [0.24, '#ffe6ad'],
            [0.52, '#a76b38'],
            [0.73, '#ecc38a'],
            [1, '#835027'],
        ]) {
            metal.addColorStop(stop, tone);
        }
        glow(0, 0, 340, '#b6905c', 0.14);
        stars(brass);
        for (const r of [214, 224, 276, 280, 343]) ring(r, brass, 0.7, 0.18);
        const outerScale = ticks(216, 192);
        const innerScale = ticks(187, 192);

        function socket(y) {
            const a = (y / 400) * Math.PI;
            return [rim * Math.cos(a), rim * Math.sin(a)];
        }
        routes((y, active) => {
            const [x, h] = socket(y);
            if (stacked) {
                strands(
                    (t) => `M${x} ${h} C${x + 48} ${h + t * 8} 127 ${y * 1.5 + t * 11} 200 ${y * 1.5 + t * 6}`,
                    active,
                    brass,
                );
                return;
            }
            if (!active) {
                for (const edge of [-1, 1]) {
                    for (let i = 0; i < 13; i++) {
                        const k = edge * (10 + i * 1.8);
                        stroke(`M${x} ${h} C208 ${h + k} 290 ${y - k * 0.9} 400 ${y + edge * 7}`, brass, 0.7, 0.26);
                    }
                }
            }
            strands((t) => `M${x} ${h} C220 ${h + t * 8} 288 ${y + t * 15} 400 ${y + t * 6}`, active, brass);
        });

        disc(0, 0, 183, '#080908');
        glow(0, 0, 154, '#7b4724', 0.25);
        for (const r of [139, 144, 148, 181, 184]) ring(r, metal, r === 144 ? 3 : 1, 0.84);

        // Two interlaced bands, with eight settings and a ninth light at the heart.
        const bands = [];
        for (const twist of [-1, 1]) {
            let band = '';
            for (let i = 0; i <= 960; i++) {
                const a = (i * tau) / 960;
                const r = rim + twist * Math.cos(a * 24) * 10;
                band += `${i ? 'L' : 'M'}${r * Math.cos(a)} ${r * Math.sin(a)}`;
            }
            const path = new Path2D(band);
            bands.push(path);
            stroke(path, shadow, 8);
            stroke(path, metal, 4.5);
            stroke(path, shadow, 1.7);
        }

        function ribbon(path, width, active = false) {
            stroke(path, '#090908', width + 4);
            stroke(path, metal, width);
            stroke(path, '#563518', width * 0.54);
            stroke(path, active ? '#ff7b32' : metal, width * 0.23);
            if (active) {
                stroke(path, fire, width * 1.4, 0.25);
                stroke(path, '#ffd194', 1);
            }
        }
        for (const side of [-1, 1]) {
            ctx.save();
            ctx.scale(side, 1);
            ribbon('M0 -36 C28 -64 5 -87 35 -106 Q54 -116 45 -127 C22 -128 16 -113 26 -110', 6);
            ribbon('M0 38 C12 80 84 80 87 103 C88 111 74 118 71 106', 6);
            ribbon('M18 57 C43 75 13 114 45 122 Q56 125 48 132', 6);
            ribbon('M35 -39 C84 -40 89 -2 117 -12 C147 -23 124 -51 109 -41 C99 -34 108 -26 114 -30', 7);
            ribbon('M33 -49 C55 -45 63 -66 83 -62 C107 -57 112 -76 103 -84 C94 -92 83 -83 88 -76', 6);
            ribbon('M41 45 C87 62 71 11 109 11 C145 11 139 45 121 41 C109 38 114 24 121 29', 7);
            ribbon('M43 32 C79 48 104 40 104 65 Q104 86 83 77 Q74 72 80 63', 6);
            ctx.restore();
        }
        ribbon('M0 -49 V-91 L-11 -112 0 -137 11 -112 0 -91 M0 54 V99 L-10 118 0 137 10 118 0 99', 7);
        routes((y, active) => {
            const [x, h] = socket(y);
            const outer = Math.abs(y) === 150;
            ctx.save();
            ctx.scale(1, Math.sign(y));
            const path = outer
                ? `-16 0 C-16 27 38 35 38 59 S78 97 ${x} ${Math.abs(h)}`
                : `16 0 C16 45 76 17 96 40 Q121 67 ${x} ${Math.abs(h)}`;
            if (active) active(`M0 0 L${path}`);
            ribbon(`M${path}`, outer ? 12 : 9, active);
            ctx.restore();
            disc(x, h, 15, shadow);
            disc(x, h, 12, active ? gold : brass);
            disc(x, h, 10.5, shadow);
            if (active) glow(x, h, 33, fire, 0.95);
            disc(x, h, active ? 5 : 4, active ? '#ffdd91' : '#90623a');
        });
        glow(0, 0, 54, fire, 0.62);
        ribbon('M0 -29 17 0 0 29 -17 0Z', 7);
        stroke('M0 -12 6 0 0 12 -6 0Z', '#ffbe6c', 2);
        disc(0, 0, 2.5, '#fff3bb');

        const mark = new Path2D('M0 -182 3 -190 0 -196 -3 -190Z');
        const braid = new Path2D();
        braid.arc(0, 0, rim + 16, 0, tau);
        for (let i = 0; i < 8; i++) {
            const [x, y] = socket(50 + i * 100);
            braid.moveTo(x + 15, y);
            braid.arc(x, y, 15, 0, tau);
        }
        return (time) => {
            ctx.save();
            ctx.rotate(-time * 0.046);
            stroke(outerScale, brass, 0.8, 0.38);
            ctx.rotate(time * 0.14);
            stroke(innerScale, brass, 0.85, 0.7);
            for (let i = 0; i < 8; i++) {
                stroke(mark, metal, 1.4);
                disc(0, -190, 1.4, spark);
                ctx.rotate(tau / 8);
            }
            ctx.restore();

            // A narrow reflection moves over the interwoven metal, not the fixed sockets.
            const x = 170 * Math.cos(time * 0.42);
            const y = 170 * Math.sin(time * 0.42);
            const sheen = ctx.createLinearGradient(-x, -y, x, y);
            sheen.addColorStop(0.35, '#fff3ca00');
            sheen.addColorStop(0.5, '#fff3ca');
            sheen.addColorStop(0.65, '#fff3ca00');
            ctx.save();
            ctx.clip(braid, 'evenodd');
            for (const band of bands) stroke(band, sheen, 3.8, 0.75);
            ctx.restore();
        };
    }

    function eisrune() {
        const frost = '#77cbff';
        const tips = [];
        glow(0, -20, 385, '#186bdf', 0.28);
        stars('#d2eeff');

        // Paint the fine vertical rays only once, then drift the two veils independently.
        function aurora(color, tint, phase) {
            const veil = document.createElement('canvas');
            veil.width = 1200;
            veil.height = 260;
            const pen = veil.getContext('2d');
            const beam = pen.createLinearGradient(0, 0, 0, -150);
            beam.addColorStop(0, color + '00');
            beam.addColorStop(0.1, color);
            beam.addColorStop(0.42, tint + '99');
            beam.addColorStop(1, tint + '00');
            pen.fillStyle = beam;
            for (let x = 0; x < veil.width; x++) {
                const fold = Math.sin(x * 0.02 + phase) * 29 + Math.cos(x * 0.036) * 11;
                const bottom = 164 + fold - Math.cos(x * 0.011 + phase) * 24;
                pen.setTransform(1, 0, 0.16, 1, x, bottom);
                pen.globalAlpha = (0.32 + random() * 0.48) * (0.7 + 0.3 * Math.sin(x * 0.049));
                pen.fillRect(0, -150, 1.4, 150);
            }
            return veil;
        }
        const veils = [aurora('#3694ff', '#555aff', 2.7), aurora('#39ffed', '#198aff', 0)];
        sky = (time) => {
            veils.forEach((veil, i) => {
                const phase = time * (i ? 0.28 : 0.19) + i * 2;
                const x = -600 + Math.sin(phase) * 108;
                const height = 265 + 35 * Math.cos(phase * 1.7);
                const opacity = (i ? 0.55 : 0.82) + 0.12 * Math.sin(phase * 2);
                ctx.save();
                ctx.globalAlpha = opacity;
                ctx.drawImage(veil, x, -height, veil.width, height);
                ctx.translate(0, 36);
                ctx.scale(1, -0.72);
                ctx.globalAlpha = opacity * 0.36;
                ctx.drawImage(veil, x, -height, veil.width, height);
                ctx.restore();
            });
        };

        for (const [level, tint] of [
            [-12, '#0f3561'],
            [9, '#08192e'],
        ]) {
            let h = level;
            for (let x = -400; x < 400; x++) {
                const ridge = level - Math.abs(x) * 0.17 - 16 * Math.sin(x * 0.048 + level) - 8 * Math.cos(x * 0.073);
                h += (ridge - h) * 0.1 + spread(2.6);
                stroke(`M${x} ${h} V20`, tint, 1.5);
                stroke(`M${x} ${h} v${random() * 5}`, frost, 1, 0.34);
                stroke(`M${x} 21 V${42 - h}`, tint, 1.4, 0.45);
            }
        }
        for (let i = 0; i < 520; i++) {
            const d = random() ** 2;
            stroke(`M${spread(400)} ${21 + d * 165} h${random() * 34}`, frost, 0.7, 0.22 * (1 - d));
        }

        function crystal(path, width = 2) {
            stroke(path, '#031026', width + 4);
            stroke(path, frost, width, 0.86);
            stroke(path, '#ddfdfa', 0.8, 0.75);
        }
        const needle = 'M0 -21 V-118 L-12 -140 0 -162 12 -140 0 -118 M0 -172 V-183';
        crystal(needle, 3.5);
        crystal('M0 22 V102 L-12 124 0 146 12 124 0 102 M0 156 V167', 3.5);
        for (const side of [-1, 1]) {
            ctx.save();
            ctx.scale(side, 1);
            crystal('M0 -76 42 -118 V-156 M42 -127 68 -153 M21 -97 V-132');
            crystal('M0 -42 86 -128 V-143 M56 -98 V-119 M75 -117 H97 L115 -135', 3);
            crystal('M0 -66 24 -90 M90 -112 H133 L155 -134 M102 -112 119 -129', 1);
            crystal('M66 -88 H147 L183 -124 M130 -88 151 -109 M149 -88 H196 L214 -106');
            crystal('M43 -66 H98 L110 -78 M114 -66 H195', 1);
            crystal('M0 37 60 97 V132 L87 159 M39 76 V120 L72 153 M39 120 V149 L50 160', 2.5);
            crystal('M0 74 25 99 V144 L12 157 M90 112 H137 L158 133 M65 87 H105 L154 136');
            crystal('M49 71 H137 L161 95 H192 M121 71 151 101 M73 71 H200', 1);
            for (const [x, y] of [
                [42, -156],
                [86, -143],
                [183, -124],
                [214, -106],
                [87, 159],
                [192, 95],
            ]) {
                tips.push([x * side, y]);
                glow(x, y, 14, frost, 0.36);
                disc(x, y, 2.3, '#d6fcf5');
            }
            ctx.restore();
        }
        routes((y, active) => {
            const v = Math.sign(y);
            const outer = Math.abs(y) === 150;
            const turn = stacked ? (outer ? 171 : 135) : outer ? 246 : 317;
            const port = stacked ? y * 1.5 : y;
            const points = `M0 0 V${22 * v} L${Math.abs(y) - 22} ${port} H${stacked ? 200 : 400}`;
            if (active) active(points);
            const color = active ? energy : '#6594ba';
            stroke(points, '#041125', 10);
            stroke(points, color, 21, active ? 0.21 : 0.05);
            stroke(points, color, 9, active ? 0.56 : 0.16);
            stroke(points, color, 4, active ? 1 : 0.44);
            stroke(points, active ? '#d9ffff' : frost, active ? 1.6 : 0.9, active ? 1 : 0.6);
            stroke(`M${turn - 42} ${port - 7 * v} h35 l7 ${v * 7} 7 ${-v * 7} H400`, color, 0.9, 0.7);
            glow(turn, port, 21, color, active ? 0.85 : 0.3);
            disc(turn, port, 3.3, active ? '#dbffff' : frost);
        });
        glow(0, 0, 71, energy, 0.46);
        stroke('M0 -24 17 0 0 24 -17 0Z', '#061329', 17);
        crystal('M0 -32 23 0 0 32 -23 0Z', 2);
        glow(0, 0, 26, energy, 0.92);
        stroke('M0 -15 10 0 0 15 -10 0Z', spark, 2);
        disc(0, 0, 3, '#f4ffff');

        const ripples = Array.from({ length: 142 }, () => [spread(400), 22 + random() ** 2 * 146, 4 + random() * 26]);
        return (time) => {
            ripples.forEach(([x, y, length], i) => {
                const wave = Math.sin(time * 2 + i * 4.7);
                const light = (0.5 + 0.5 * Math.cos(time * 2.5 + i * 0.26)) ** 3;
                if (light > 0.05) stroke(`M${x + 6 * wave} ${y}h${length}`, frost, 1, light * (1 - y / 200) * 0.6);
            });
            tips.forEach(([x, y]) => {
                const light = (0.5 + 0.5 * Math.cos(time * 2.6 - Math.abs(x) * 0.03 - y * 0.022)) ** 5;
                glow(x, y, 22, energy, light * 0.95);
                disc(x, y, 2.6, '#eaffff', light);
            });
        };
    }

    const animate = { weltesche, wurzelstrom, weltenring, eisrune }[design]();
    layers.push(snapshot());

    function signal(route, core, elapsed) {
        const tail = Math.round(route.length * 0.11);
        const position = ((elapsed % 2.8) / 2.42) * route.length;
        const head = Math.floor(position);
        const arrival = Math.max(0, 1 - Math.abs(position - core) / tail);
        if (arrival > 0) {
            glow(0, 0, 34 + 32 * arrival, energy, arrival * 0.65);
            glow(0, 0, 12 + 15 * arrival, spark, arrival * 0.9);
        }
        if (position === 0 || head >= route.length + tail - 1) return;

        const start = Math.max(0, head - tail);
        const end = Math.min(head, route.length - 1);
        const from = route[start];
        const to = route[end];
        const next = route[end + 1] ?? to;
        const x = to.x + (next.x - to.x) * (position - head);
        const y = to.y + (next.y - to.y) * (position - head);
        const ray = ctx.createLinearGradient(from.x, from.y, x, y);
        ray.addColorStop(0, spark + '00');
        ray.addColorStop(0.7, spark);
        ray.addColorStop(1, '#ffffff');
        const trail = new Path2D();
        trail.moveTo(from.x, from.y);
        for (let i = start + 1; i <= end; i++) trail.lineTo(route[i].x, route[i].y);
        trail.lineTo(x, y);
        const light = 1 - Math.max(0, position - route.length + 1) / tail;
        stroke(trail, ray, 10, light * 0.18);
        stroke(trail, ray, 4, light * 0.48);
        stroke(trail, ray, 1.8, light);
        glow(x, y, 26, energy, light * 0.88);
        glow(x, y, 13, spark, light);
        disc(x, y, 3.1, '#ffffff', light);
    }

    return (host, area) => {
        ctx.clearRect(-400, -200, 800, 400);
        const inbound = [];
        const outbound = [];
        for (const layer of layers) layer(host, area, inbound, outbound);
        const still = snapshot();
        // Both halves were drawn outwards. Travel from the host through the core to the destination.
        const route = [...inbound.reverse(), ...outbound];
        return (time, elapsed) => {
            ctx.clearRect(-400, -200, 800, 400);
            sky?.(time);
            still();
            animate(time);
            signal(route, inbound.length, elapsed);
        };
    };
};
