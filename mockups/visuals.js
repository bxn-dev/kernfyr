// One still drawing per selection, centred on the meeting point of all eight paths.
window.drawTree = function (design, host, area, stacked) {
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

    function stroke(path, color, width = 1, opacity = 1) {
        ctx.strokeStyle = color;
        ctx.lineWidth = width;
        ctx.globalAlpha = opacity;
        ctx.stroke(new Path2D(path));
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

    function ticks(radius, count, color, opacity) {
        ctx.save();
        for (let i = 0; i < count; i++) {
            const length = i % 12 === 0 ? 11 : i % 3 === 0 ? 5 : 2;
            stroke(`M0 ${radius}v${length}`, color, 0.7, opacity);
            ctx.rotate(tau / count);
        }
        ctx.restore();
    }

    // Narrow screens put hosts above the tree and destinations below it.
    function routes(draw) {
        for (const [direction, selection] of [
            [-1, host],
            [1, area],
        ]) {
            ctx.save();
            if (stacked) ctx.transform(0, direction, 1, 0, 0, 0);
            else ctx.scale(direction, 1);
            for (const i of [0, 1, 2, 3]) {
                if (i !== selection) draw(i * 100 - 150, false, direction);
            }
            draw(selection * 100 - 150, true, direction);
            ctx.restore();
        }
    }

    function strands(curve, active, color) {
        if (active) {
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
        glow(0, -40, 293, '#d0632e', 0.13);
        stars('#ffa951');
        ring(161, gold, 0.7, 0.37);
        ring(165, gold, 0.5, 0.28);
        ticks(167, 240, gold, 0.43);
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
    }

    function wurzelstrom() {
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
            const end = (t, bend = 0) => `S${outer ? 193 : 184} ${y * 0.72 + weave + t * 16 + bend}
                253 ${y * 0.76 + weave * 0.6 + t * 14} S307 ${y - weave * 0.6 + t * 15} 400 ${y + t * 6}`;
            for (let i = 0; i < 50; i++) {
                const t = (i - 25) * 0.09;
                const channel = `M0 ${v * (arch + t * 8)} C56 ${v * (arch + t * 7)} 63 ${v * (8 + t * 14)}
                    119 ${v * (30 + weave * 0.5 + t * 10)} ${end(t, 32 * Math.sin(i * 17 + side * y))}`;
                stroke(channel, i % 4 ? ice : '#faf2dd', 0.7, 0.19 + 0.12 * Math.cos(i * 13 + y));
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
            stroke(grain, i % 3 ? gold : fire, 0.7, 0.25 + random() * 0.4);
        }
        glow(0, 0, 80, fire, 0.46);
        glow(0, 0, 24, fire, 0.78);
        stroke('M-16 0 0 -7 16 0 0 7Z', '#ffbd6b', 1.4);
        disc(0, 0, 3.5, '#fff3bb');
        ctx.restore();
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
        ticks(216, 192, brass, 0.3);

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
            for (const edge of [-1, 1]) {
                for (let i = 0; i < 13; i++) {
                    const k = edge * (10 + i * 1.8);
                    stroke(`M${x} ${h} C208 ${h + k} 290 ${y - k * 0.9} 400 ${y + edge * 7}`, brass, 0.7, 0.26);
                }
            }
            strands((t) => `M${x} ${h} C220 ${h + t * 8} 288 ${y + t * 15} 400 ${y + t * 6}`, active, brass);
        });

        disc(0, 0, 183, '#080908');
        glow(0, 0, 154, '#7b4724', 0.25);
        for (const r of [139, 144, 148, 181, 184]) ring(r, metal, r === 144 ? 3 : 1, 0.84);
        ticks(187, 192, brass, 0.63);

        // Two interlaced bands, with eight settings and a ninth light at the heart.
        for (const twist of [-1, 1]) {
            let band = '';
            for (let i = 0; i <= 960; i++) {
                const a = (i * tau) / 960;
                const r = rim + twist * Math.cos(a * 24) * 10;
                band += `${i ? 'L' : 'M'}${r * Math.cos(a)} ${r * Math.sin(a)}`;
            }
            stroke(band, shadow, 8);
            stroke(band, metal, 4.5);
            stroke(band, shadow, 1.7);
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
                ? `M-16 0 C-16 27 38 35 38 59 S78 97 ${x} ${Math.abs(h)}`
                : `M16 0 C16 45 76 17 96 40 Q121 67 ${x} ${Math.abs(h)}`;
            ribbon(path, outer ? 12 : 9, active);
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
    }

    function eisrune() {
        const frost = '#78dacf';
        const fjord = '#0a191e';
        glow(0, -20, 350, '#226f82', 0.32);
        stars('#a5d7de');

        // A curtain of northern lights behind the ridge, reflected in the water.
        for (let x = -400; x < 400; x++) {
            const wave = Math.sin(x * 0.021) * 28 + Math.cos(x * 0.033) * 13;
            const bottom = -81 + wave - Math.cos(x * 0.014) * 32;
            const light = ctx.createLinearGradient(x, bottom, x, bottom - 110);
            light.addColorStop(0, '#74f6c300');
            light.addColorStop(0.12, '#74f6c3');
            light.addColorStop(1, '#2787d000');
            stroke(`M${x} ${bottom} l-18 -120`, light, 1, 0.02 + random() * 0.1);
        }

        for (const [level, tint] of [
            [-12, '#11303a'],
            [9, fjord],
        ]) {
            let h = level;
            for (let x = -400; x < 400; x++) {
                const ridge = level - Math.abs(x) * 0.17 - 16 * Math.sin(x * 0.048 + level) - 8 * Math.cos(x * 0.073);
                h += (ridge - h) * 0.1 + spread(2.6);
                stroke(`M${x} ${h} V20`, tint, 1.5);
                stroke(`M${x} ${h} v${random() * 5}`, ice, 1, 0.23);
                stroke(`M${x} 21 V${42 - h}`, tint, 1.4, 0.45);
            }
        }
        for (let i = 0; i < 520; i++) {
            const d = random() ** 2;
            stroke(`M${spread(400)} ${21 + d * 165} h${random() * 34}`, ice, 0.7, 0.22 * (1 - d));
        }

        function crystal(path, width = 2) {
            stroke(path, '#040d11', width + 4);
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
            const points = `M0 0 V${22 * v} L${Math.abs(y) - 22} ${port} H400`;
            const color = active ? fire : frost;
            stroke(points, '#050d11', 9);
            stroke(points, color, 19, 0.07);
            stroke(points, color, 8, 0.24);
            stroke(points, color, 3, active ? 1 : 0.53);
            stroke(points, active ? '#ffe4a0' : ice, 0.9, active ? 1 : 0.61);
            stroke(`M${turn - 42} ${port - 7 * v} h35 l7 ${v * 7} 7 ${-v * 7} H400`, color, 0.9, 0.7);
            glow(turn, port, 21, color, active ? 0.85 : 0.3);
            disc(turn, port, 3.3, active ? '#ffd893' : ice);
        });
        glow(0, 0, 71, '#49fff1', 0.21);
        stroke('M0 -24 17 0 0 24 -17 0Z', '#0a1718', 17);
        crystal('M0 -32 23 0 0 32 -23 0Z', 2);
        glow(0, 0, 26, fire, 0.82);
        stroke('M0 -15 10 0 0 15 -10 0Z', '#ffbe6c', 2);
        disc(0, 0, 3, '#fff3bb');
    }

    ({ weltesche, wurzelstrom, weltenring, eisrune })[design]();
};
