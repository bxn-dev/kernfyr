// Engrave once per design and layout. A selection only repaints the two active cables.
window.createTree = function (design, stacked, online) {
    const canvas = document.querySelector('canvas');
    const width = stacked ? 1200 : 1600;
    if (canvas.width !== width) canvas.width = width;
    const ctx = canvas.getContext('2d');
    ctx.setTransform(2, 0, 0, 2, width / 2, 400);
    ctx.clearRect(-400, -200, 800, 400);
    ctx.lineJoin = ctx.lineCap = 'round';

    // Keep the fibres and sparks in place when changing the highlighted route.
    let seed = 1985;
    const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
    const spread = (amount) => (random() * 2 - 1) * amount;
    const tau = Math.PI * 2;
    const fire = '#ff5325';
    const gold = '#ffb061';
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

    // The light and the root fibres share the same evenly spaced samples.
    const guides = new Map();
    function pathPoints(path) {
        if (guides.has(path)) return guides.get(path);
        const guide = document.createElementNS('http://www.w3.org/2000/svg', 'path');
        guide.setAttribute('d', path);
        const length = guide.getTotalLength();
        const spacing = design === 'eisrune' ? 1 : 5;
        const steps = Math.ceil(length / spacing);
        const points = Array.from({ length: steps + 1 }, (_, i) => guide.getPointAtLength((length * i) / steps));
        guides.set(path, points);
        return points;
    }

    // Follow the same mirrored paths as the cables. Only the ice rune has sharp corners.
    function sample(path) {
        const matrix = ctx.getTransform();
        return pathPoints(path).map((p) => {
            const point = matrix.transformPoint(p);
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
            draw(index * 100 - 150, line ? (path) => line.unshift(...sample(path)) : null, direction, index);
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
        // Each socket has one guide, sampled from the crystal outwards. The shorter
        // portrait curves leave room between the four ports on each side of the crystal.
        const roots = stacked
            ? [
                  'C36 -57 21 -94 75 -135 S141 -153 163 -209 Q169 -225 186 -225',
                  'C67 -21 71 -15 104 -51 S147 -75 184 -75',
                  'C46 16 70 48 102 49 S147 75 182 75',
                  'C26 40 34 106 86 136 S139 170 153 206 Q160 225 184 225',
              ]
            : [
                  'C40 -62 52 -86 116 -88 S192 -165 266 -156 S311 -150 376 -150',
                  'C66 -22 89 -9 147 -25 S203 -72 272 -53 S341 -50 376 -50',
                  'C72 21 72 41 143 34 S213 64 262 56 S326 50 376 50',
                  'C44 69 83 77 133 95 S191 157 246 148 S316 150 376 150',
                  'C42 -64 60 -109 131 -101 S207 -151 256 -146 S337 -150 376 -150',
                  'C45 -17 78 -36 121 -31 S199 -31 265 -57 S324 -50 376 -50',
                  'C83 26 119 11 163 39 S245 64 295 52 S340 50 376 50',
                  'C43 67 67 98 136 101 S222 169 274 154 S354 150 376 150',
              ];
        const socket = (stacked ? 200 : 400) - 12;
        const rim = 7; // Seven 5px samples from the centre to the outer edge of the crystal.
        const streams = [];
        const cool = '#66dbff';
        const blue = '#016dae';
        const ember = '#fc3005';
        const pixels = [];
        glow(0, 0, 370, '#004765', 0.38);
        ctx.fillStyle = cool;
        for (let x = -390; x < 400; x += 12) {
            for (let y = -192; y < 200; y += 12) {
                const power = (0.06 + random() ** 7 * 0.29) * (1 - (y / 200) ** 4);
                ctx.globalAlpha = power;
                ctx.fillRect(x, y, 1, 1);
                const distance = Math.hypot(x, y);
                if (distance > 47 && distance < 240) pixels.push({ x, y, distance, power });
            }
        }

        function root(trunk, lane) {
            const points = pathPoints(trunk);
            const fibres = Array.from({ length: 25 }, () => new Path2D());
            for (let j = rim; j < points.length - 1; j++) {
                const { x, y } = points[j];
                const before = points[j - 1];
                const after = points[j + 1];
                const angle = Math.atan2(after.y - before.y, after.x - before.x);
                const t = j / (points.length - 1);
                const taper = Math.min(1, j / 15, (points.length - 2 - j) / 14);
                const radius = taper * (17 - 7 * t) * (1 + 0.26 * Math.sin(t * 19 + lane));
                fibres.forEach((fibre, i) => {
                    const v = (i - 12) / 12;
                    const twist = 0.65 + 0.55 * Math.cos(t * (17 + v * 3) + lane + 3 * v);
                    const offset = radius * v * (twist + 0.19 * Math.sin(t * 23 + i));
                    fibre.lineTo(x - Math.sin(angle) * offset, y + Math.cos(angle) * offset);
                });
            }
            return { points, fibres, transform: ctx.getTransform() };
        }

        routes((_, active, side, index) => {
            const lane = index + (side < 0 ? 0 : 4);
            const trunk = `M0 0 ${roots[stacked ? index : lane]} H${socket}`;
            const offline = side < 0 && !online[index];
            if (!active) streams[lane] = { ...root(trunk, lane), side, index, offline };
            else active(trunk);
            const { points, fibres } = streams[lane];
            const color = active ? gold : offline ? '#7394a1' : cool;
            const halo = active ? ember : blue;
            const power = active ? 1 : offline ? 0.16 : 0.56;
            if (active) stroke(trunk, '#0f0805', 17);
            ctx.globalCompositeOperation = 'lighter';
            for (let i = rim; i < points.length; i += 2) {
                const { x, y } = points[i];
                glow(x, y, 38, halo, 0.12 * power);
                glow(x, y, 15, halo, 0.44 * power);
            }
            ctx.lineCap = 'butt';
            fibres.forEach((fibre, i) => {
                const strength = power * (1 - Math.abs(i - 12) * 0.033);
                if (i % 3 === 0) {
                    stroke(fibre, halo, 4, strength * 0.28);
                    ctx.setLineDash([2, 4, 13, 9, 3, 3, 5, 16]);
                    ctx.lineDashOffset = i * 19;
                }
                stroke(fibre, color, i % 3 ? 0.55 : 1.4, strength * (i % 3 ? 0.51 : 0.84));
                ctx.setLineDash([]);
            });
            stroke(`${trunk} h12`, color, active ? 1.8 : 1, power);
            const tip = points.at(-1);
            ctx.translate(tip.x, tip.y);
            glow(0, 0, 22, halo, power);
            ctx.globalCompositeOperation = 'source-over';
            disc(0, 0, 5, '#040d13');
            ring(5.5, color, 1, power);
            if (!offline) disc(0, 0, 2.5, active ? '#fffbd0' : cool);
        });

        // The crystal sits in front of the eight converging guides.
        glow(0, 0, 94, ember, 0.47);
        disc(0, 0, 35, '#050b10');
        ring(35, gold, 1, 0.84);
        ring(38, fire, 0.8, 0.65);
        stroke(ticks(40, 96), gold, 1, 0.64);
        const crystal = 'M0 -29 24 0 0 29 -24 0Z';
        ctx.save();
        ctx.clip(new Path2D(crystal));
        glow(0, 0, 47, ember, 1);
        for (let i = 0; i < 32; i++) {
            ctx.rotate(tau / 32);
            ctx.globalAlpha = 0.1 + random() ** 2 * 0.6;
            ctx.fillStyle = i % 2 ? '#380a03' : gold;
            ctx.fill(new Path2D(`M0 0L45 ${spread(27)} 45 0Z`));
        }
        ctx.restore();
        stroke(crystal, gold, 1.5);
        stroke('M0 -18 15 0 0 18 -15 0Z', '#fff0bb', 1.3);
        glow(0, 0, 21, fire, 1);
        glow(0, 0, 12, spark, 1);
        disc(0, 0, 4, '#ffffff');

        function particle(color) {
            const image = document.createElement('canvas');
            image.width = image.height = 32;
            const pen = image.getContext('2d');
            const light = pen.createRadialGradient(16, 16, 0, 16, 16, 16);
            light.addColorStop(0, '#ffffff');
            light.addColorStop(0.13, color);
            light.addColorStop(0.34, color + '54');
            light.addColorStop(1, color + '00');
            pen.fillStyle = light;
            pen.fillRect(0, 0, 32, 32);
            pen.fillStyle = '#fffde5';
            pen.fillRect(14, 14, 4, 4);
            return image;
        }
        const hot = particle('#ff5008');
        const cold = particle('#19caff');
        function light(image, x, y, radius, alpha, length = radius) {
            if (alpha < 0.065) return;
            ctx.globalAlpha = alpha;
            ctx.drawImage(image, x - length, y - radius, length * 2, radius * 2);
        }

        const bits = Array.from({ length: stacked ? 140 : 230 }, () => ({
            x: spread(width / 4),
            y: spread(196),
            radius: 3 + random() ** 4 * 10,
            life: 3 + random() * 6,
        }));
        const wake = Array.from({ length: stacked ? 230 : 380 }, () => ({
            start: random() * 1.2 - 0.2,
            drift: spread(32),
            radius: 4 + random() ** 3 * 8,
            life: 0.6 + random() * 1.2,
        }));
        function trail(time, route, phase) {
            wake.forEach((p, i) => {
                const age = (time / p.life + i * 0.61) % 1;
                const t = p.start + age * 0.2;
                if (t <= 0 || t >= 1) return;
                const { x, y, angle } = along(route, t * (route.length - 1));
                const fade = Math.min(1, (x * x + y * y - 36 ** 2) / 1400);
                if (fade <= 0) return;
                const heat = Math.max(0, 1 - Math.abs(phase - t) * 7);
                const offset = p.drift * (0.25 + age) * (0.67 + 1.25 * heat);
                ctx.save();
                ctx.translate(x, y);
                ctx.rotate(angle);
                light(hot, 0, offset, p.radius, fade * Math.sin(age * Math.PI) ** 2, p.radius * (1.3 + heat * 2.4));
                ctx.restore();
            });
        }

        function wave(t) {
            const radius = 43 + 186 * t * (2 - t);
            ctx.fillStyle = gold;
            for (const { x, y, distance, power } of pixels) {
                const delta = Math.abs(distance - radius);
                if (delta > 36) continue;
                const intensity = (1 - delta / 36) * (1 - t);
                const size = 1 + power * intensity * 12;
                ctx.globalAlpha = intensity * (0.3 + power * 2);
                ctx.fillRect(x - size / 2, y - size / 2, size, size);
            }
            ctx.setLineDash([0.8, 3, 6, 4]);
            ring(radius, gold, 1, (1 - t) ** 2);
        }

        return (time, phase, { route, core, host, area }) => {
            if (!online[host]) return;
            ctx.save();
            ctx.globalCompositeOperation = 'lighter';
            ctx.lineCap = 'butt';
            ctx.setLineDash([16, 4, 4, 4, 2, 79, 6, 7, 3, 58]);
            streams.forEach(({ points, fibres, side, index, transform, offline }, i) => {
                if (offline) return;
                const active = (side < 0 ? host : area) === index;
                ctx.setTransform(transform);
                for (const j of [2, 7, 12, 17, 22]) {
                    ctx.lineDashOffset = i * 43 + j * 7 - side * time * (active ? 145 + j * 4 : 33 + j);
                    stroke(fibres[j], active ? spark : cool, j === 12 ? 2 : 1.4, active ? 1 : 0.78);
                }
                if (!active) {
                    const cycle = (time / 3.2 + i * 0.62) % 1;
                    const pos = rim + (points.length - 2 - rim) * (side < 0 ? 1 - cycle : cycle);
                    const { x, y } = along(points, pos);
                    light(cold, x, y, 19, Math.sin(cycle * Math.PI));
                }
            });
            ctx.restore();
            ctx.save();
            ctx.globalCompositeOperation = 'lighter';
            bits.forEach((p, i) => {
                const age = (time / p.life + i * 0.61) % 1;
                const y = p.y + (0.5 - age) * 70;
                light(cold, p.x, y, p.radius, Math.sin(age * Math.PI) ** 2 * 0.62);
            });
            trail(time, route, phase);
            if (phase > 1) {
                const t = Math.min(1, (phase - 1) * 6.5);
                const tip = route.at(-1);
                ctx.save();
                ctx.translate(tip.x, tip.y);
                light(hot, 0, 0, 53, (1 - t) ** 2);
                ring(6 + 45 * t * (2 - t), gold, 1.5, (1 - t) ** 2);
                for (let i = 0; i < 24; i++) {
                    ctx.rotate(tau / 24);
                    light(hot, 7 + (24 + (i % 5) * 13) * t, 0, 5, (1 - t) ** 2, 10);
                }
                ctx.restore();
            }
            const age = phase - core;
            const flare = Math.max(0, 1 - Math.abs(age) * 7) ** 2;
            light(hot, 0, 0, 15, 0.37 + flare * 0.63, 84 + flare * 135);
            light(hot, 0, 0, 3, 0.57 + flare * 0.43, 105 + flare * 236);
            ctx.save();
            ctx.rotate(time * 0.6);
            for (let i = 0; i < 4; i++) {
                ctx.rotate(tau / 4);
                ring(45, gold, 1.4, 0.9, 0, 0.7);
                light(hot, 45, 0, 9, 1);
            }
            ctx.restore();
            if (age > 0 && age < 0.34) wave(age / 0.34);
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

    function along(points, position) {
        const i = Math.floor(position);
        const from = points[i];
        const to = points[i + 1] ?? from;
        const dx = to.x - from.x;
        const dy = to.y - from.y;
        return { x: from.x + dx * (position - i), y: from.y + dy * (position - i), angle: Math.atan2(dy, dx) };
    }

    function signal(route, core, position) {
        const tail = Math.round(route.length * 0.11);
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
        const { x, y } = along(route, Math.min(position, route.length - 1));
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
        if (design === 'wurzelstrom') {
            const size = 6.5 * (1 - arrival) * light * Math.min(1, (position * 3) / tail);
            glow(x, y, 50, fire, light * 0.52);
            glow(x, y, 19, '#ffb825', light * 0.9);
            ctx.save();
            ctx.translate(x, y);
            ctx.rotate(Math.PI / 4);
            ctx.globalAlpha = light;
            ctx.fillStyle = '#802004';
            ctx.fillRect(-size, -size, 2 * size, 2 * size);
            ctx.strokeStyle = '#fff08e';
            ctx.lineWidth = 1.5;
            ctx.strokeRect(-size, -size, 2 * size, 2 * size);
            ctx.fillStyle = '#ffdf77';
            ctx.fillRect(-size * 0.65, -size * 0.65, 1.3 * size, 1.3 * size);
            ctx.restore();
        }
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
        const flow = { route, core: inbound.length / route.length, host, area };
        return (time, elapsed) => {
            ctx.clearRect(-400, -200, 800, 400);
            sky?.(time);
            still();
            const phase = (elapsed % 2.8) / 2.42;
            animate(time, phase, flow);
            if (online[host]) signal(route, inbound.length, phase * route.length);
        };
    };
};
