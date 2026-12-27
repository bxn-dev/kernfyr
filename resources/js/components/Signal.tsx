import { useContext, useEffect, useRef, useState } from 'react';
import { LivePaused } from './Controls';
import { Icon } from './Icon';
import { drawRoots, type RootState } from './wurzelstrom';

export type { Port } from './wurzelstrom';

export function Signal({ ports, online, lane, active }: RootState) {
    const canvas = useRef<HTMLCanvasElement>(null);
    const elapsed = useRef(0);
    const livePaused = useContext(LivePaused);
    const canPlay = !!ports && online && !livePaused;
    const [paused, setPaused] = useState(false);

    useEffect(() => {
        const element = canvas.current!;
        const ctx = element.getContext('2d');
        if (!ctx) return;

        let draw: ((time: number) => void) | undefined;
        const resize = new ResizeObserver(([entry]) => {
            const { width, height } = entry.contentRect;
            if (!width || !height) return;
            draw = drawRoots(ctx, width, height, { ports, online, lane, active });
            draw(elapsed.current);
        });
        resize.observe(element);
        if (!canPlay || paused) return () => resize.disconnect();

        const motion = matchMedia('(prefers-reduced-motion: reduce)');
        let visible = false;
        let frame = 0;
        let last = 0;

        function tick(now: number) {
            if (now - last >= 1000 / 30 - 1) {
                elapsed.current += (now - last) / 1000;
                last = now;
                draw?.(elapsed.current);
            }
            frame = requestAnimationFrame(tick);
        }

        function playback() {
            cancelAnimationFrame(frame);
            if (!motion.matches && visible && !document.hidden) {
                last = performance.now();
                frame = requestAnimationFrame(tick);
            }
        }

        const observer = new IntersectionObserver(([entry]) => {
            visible = entry.isIntersecting;
            playback();
        });
        observer.observe(element);
        motion.addEventListener('change', playback);
        document.addEventListener('visibilitychange', playback);
        return () => {
            cancelAnimationFrame(frame);
            resize.disconnect();
            observer.disconnect();
            motion.removeEventListener('change', playback);
            document.removeEventListener('visibilitychange', playback);
        };
    }, [ports, online, lane, active, canPlay, paused]);

    const label = paused ? 'Animation fortsetzen' : 'Animation pausieren';
    return (
        <>
            <canvas ref={canvas} className="signal" aria-hidden="true" />
            {canPlay && (
                <button
                    className="plain signal-motion"
                    type="button"
                    aria-label={label}
                    title={label}
                    onClick={() => setPaused(!paused)}
                >
                    <Icon icon={paused ? 'play' : 'pause'} size={16} />
                </button>
            )}
        </>
    );
}
