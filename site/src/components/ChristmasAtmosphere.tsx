import { useEffect, useRef, type FC } from 'react';
import type { ViewMode } from '../types/theme';

interface ChristmasAtmosphereProps {
  enabled: boolean;
  view: ViewMode;
  prefersReducedMotion: boolean;
}

interface AmbientFlake {
  x: number;
  y: number;
  r: number;
  vy: number;
  vx: number;
  phase: number;
  alpha: number;
  warm: boolean;
}

const GARLAND_BULBS: Array<{ x: number; y: number; color: string; delay: string; size: number }> = [
  { x: 4, y: 8.5, color: '#FFD479', delay: '0s', size: 2.3 },
  { x: 11, y: 14.5, color: '#FF7A8A', delay: '0.6s', size: 2.0 },
  { x: 18, y: 11.5, color: '#7CE2F2', delay: '1.2s', size: 2.1 },
  { x: 25, y: 5.5, color: '#FFFDF8', delay: '0.3s', size: 1.8 },
  { x: 32, y: 12.0, color: '#FFD479', delay: '1.7s', size: 2.4 },
  { x: 39, y: 15.0, color: '#6EE0A8', delay: '0.9s', size: 2.0 },
  { x: 46, y: 9.0, color: '#FF7A8A', delay: '2.1s', size: 2.2 },
  { x: 53, y: 5.5, color: '#FFD479', delay: '0.4s', size: 2.3 },
  { x: 60, y: 12.5, color: '#7CE2F2', delay: '1.5s', size: 2.1 },
  { x: 67, y: 15.0, color: '#FFD479', delay: '2.4s', size: 2.3 },
  { x: 74, y: 9.5, color: '#FF7A8A', delay: '0.8s', size: 2.0 },
  { x: 81, y: 5.5, color: '#FFFDF8', delay: '1.9s', size: 1.8 },
  { x: 88, y: 13.0, color: '#FFD479', delay: '0.2s', size: 2.4 },
  { x: 95, y: 10.0, color: '#7CE2F2', delay: '1.3s', size: 2.1 },
];

export const ChristmasAtmosphere: FC<ChristmasAtmosphereProps> = ({
  enabled,
  view,
  prefersReducedMotion,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !enabled || prefersReducedMotion || view === 'docs') return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    let rafId: number | null = null;
    let w = window.innerWidth;
    let h = window.innerHeight;
    let dpr = Math.min(window.devicePixelRatio || 1, 2);

    const resize = () => {
      w = window.innerWidth;
      h = window.innerHeight;
      dpr = Math.min(window.devicePixelRatio || 1, 2);
      canvas.width = Math.max(1, Math.round(w * dpr));
      canvas.height = Math.max(1, Math.round(h * dpr));
    };
    resize();
    window.addEventListener('resize', resize, { passive: true });

    const count = Math.min(44, Math.max(22, Math.round(w / 36)));
    const flakes: AmbientFlake[] = Array.from({ length: count }, (_, idx) => ({
      x: Math.random() * w,
      y: Math.random() * h,
      r: 1.0 + Math.random() * 2.3,
      vy: 15 + Math.random() * 24,
      vx: -5 - Math.random() * 11,
      phase: Math.random() * Math.PI * 2,
      alpha: 0.22 + Math.random() * 0.42,
      warm: idx % 5 === 0,
    }));

    let last = performance.now();
    const tick = (now: number) => {
      if (document.hidden) {
        rafId = requestAnimationFrame(tick);
        last = now;
        return;
      }
      const dt = Math.min(0.05, (now - last) / 1000);
      last = now;
      const t = now / 1000;

      ctx.save();
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, w, h);

      for (const f of flakes) {
        f.x += (f.vx + Math.sin(t * 0.75 + f.phase) * 10) * dt;
        f.y += f.vy * dt;
        if (f.y > h + 8) {
          f.y = -8;
          f.x = Math.random() * w;
        }
        if (f.x < -8) {
          f.x = w + 8;
        }
        const twinkle = 0.72 + 0.28 * Math.sin(t * 1.6 + f.phase);
        const a = f.alpha * twinkle;
        ctx.fillStyle = f.warm ? '#FFE8AD' : '#EBF6FF';
        ctx.globalAlpha = a * 0.34;
        ctx.beginPath();
        ctx.arc(f.x, f.y, f.r * 2.15, 0, Math.PI * 2);
        ctx.fill();
        ctx.globalAlpha = a;
        ctx.beginPath();
        ctx.arc(f.x, f.y, f.r * 0.72, 0, Math.PI * 2);
        ctx.fill();
      }

      ctx.restore();
      rafId = requestAnimationFrame(tick);
    };

    rafId = requestAnimationFrame(tick);
    return () => {
      if (rafId !== null) cancelAnimationFrame(rafId);
      window.removeEventListener('resize', resize);
    };
  }, [enabled, view, prefersReducedMotion]);

  if (!enabled || view === 'docs') return null;

  const topClass = view === 'gallery' ? 'top-[60px]' : 'top-16';
  const showSnowCanvas = !prefersReducedMotion;

  return (
    <>
      {/* Delicate architectural winter fairy-light hairline tucked right beneath the header */}
      <div
        aria-hidden="true"
        className={`k-xmas-garland fixed ${topClass} left-0 right-0 h-[22px] z-30 pointer-events-none select-none overflow-hidden`}
      >
        <svg
          viewBox="0 0 100 22"
          preserveAspectRatio="none"
          className="w-full h-full block"
        >
          <path
            d="M 0,1 Q 12.5,17 25,2 Q 37.5,17 50,2 Q 62.5,17 75,2 Q 87.5,17 100,1"
            fill="none"
            stroke="rgba(255, 212, 121, 0.22)"
            strokeWidth="0.35"
            vectorEffect="non-scaling-stroke"
          />
        </svg>
        {GARLAND_BULBS.map((bulb, idx) => (
          <span
            key={idx}
            className="k-xmas-bulb"
            style={{
              left: `${bulb.x}%`,
              top: `${bulb.y}px`,
              width: `${bulb.size * 2}px`,
              height: `${bulb.size * 2}px`,
              background: bulb.color,
              boxShadow: `0 0 8px 1px ${bulb.color}`,
              animationDelay: bulb.delay,
            }}
          />
        ))}
      </div>

      {/* Subtle ambient winter snow motes across landing & Gallery (paused on Docs for distraction-free reading) */}
      {showSnowCanvas && (
        <canvas
          ref={canvasRef}
          aria-hidden="true"
          className="fixed inset-0 w-full h-full pointer-events-none z-[15]"
        />
      )}
    </>
  );
};
