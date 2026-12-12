// The openui-gtk story video: a calm product film in the iris palette of the SDK's own design
// system. One thing at a time; sentence cards whose words resolve out of a blur; the real app
// footage (captured at 2x by scripts/capture-story.sh, never mocked up) as cropped floating
// cards with soft layered shadows, a slow push-in and a background that drifts slower; beats
// joined by cross-blurs. The timeline (and the voice-over cue points the mix reads) lives in
// timeline.json.
import React from 'react';
import {
	AbsoluteFill,
	Easing,
	OffthreadVideo,
	Sequence,
	continueRender,
	delayRender,
	interpolate,
	spring,
	staticFile,
	useCurrentFrame,
	useVideoConfig,
} from 'remotion';
import TL from './timeline.json';

export const FPS = TL.fps;
export const W = 1920;
export const H = 1080;
export const STORY_FRAMES = Math.round(TL.duration * FPS);
const fr = (s: number) => Math.round(s * FPS);
const CLAMP = {extrapolateLeft: 'clamp', extrapolateRight: 'clamp'} as const;
const OUT = Easing.bezier(0.16, 1, 0.3, 1);
const IN = Easing.bezier(0.5, 0, 0.75, 0);
const INOUT = Easing.bezier(0.45, 0, 0.25, 1);

// ---------------------------------------------------------------- palette (openui-gtk iris)
const C = {
	canvas: '#f6f5f2',
	ink: '#1b1a17',
	muted: '#77736b',
	accent: '#5b3fd6',
	darkCanvas: '#151412',
	darkInk: '#f1efe9',
	darkMuted: '#a29d93',
	ring: '#8d78f7',
};
const SANS = 'Inter, sans-serif';
const MONO = '"JetBrains Mono", monospace';
const mix = (a: string, b: string, t: number) => {
	const p = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
	const [x, y] = [p(a), p(b)];
	return `rgb(${x.map((v, i) => Math.round(v + (y[i] - v) * t)).join(',')})`;
};

// ---------------------------------------------------------------- props (video/prep.py)
type Clip = {src: string; w: number; h: number; dur: number};
export type Props = {
	scale: number;
	sales: {view: Clip; source: Clip; inspector: Clip; status: Clip; marks: Record<string, number>};
	ops: {clip: Clip; marks: Record<string, number>; alerts: number[]; kpis: number[]; ack: number[]; sizes: {t: number; w: number}[]};
	runner: {clip: Clip; marks: Record<string, number>};
	live: Clip;
};

// ---------------------------------------------------------------- fonts
const FONTS: [string, string, string][] = [
	['Inter', 'fonts/inter-latin-400-normal.woff2', '400'],
	['Inter', 'fonts/inter-latin-500-normal.woff2', '500'],
	['Inter', 'fonts/inter-latin-600-normal.woff2', '600'],
	['Inter', 'fonts/inter-latin-700-normal.woff2', '700'],
	['JetBrains Mono', 'fonts/jetbrains-mono-latin-400-normal.woff2', '400'],
	['JetBrains Mono', 'fonts/jetbrains-mono-latin-500-normal.woff2', '500'],
];
let fontsLoading: Promise<void> | null = null;
const useFonts = () => {
	const [handle] = React.useState(() => delayRender('fonts'));
	React.useEffect(() => {
		fontsLoading =
			fontsLoading ??
			Promise.all(
				FONTS.map(([family, file, weight]) =>
					new FontFace(family, `url(${staticFile(file)})`, {weight}).load().then((f) => {
						document.fonts.add(f);
					}),
				),
			).then(() => undefined);
		fontsLoading.then(() => continueRender(handle));
	}, [handle]);
};

// ---------------------------------------------------------------- motion helpers
// In: from an 18 px blur, rising a little; out: back into a blur. The only transition.
const blurInOut = (f: number, a: number, b: number, o: {inDur?: number; outDur?: number; blur?: number; rise?: number} = {}) => {
	const {inDur = 12, outDur = 10, blur = 18, rise = 10} = o;
	const pin = interpolate(f, [a, a + inDur], [0, 1], {...CLAMP, easing: OUT});
	const pout = interpolate(f, [b - outDur, b], [0, 1], {...CLAMP, easing: IN});
	return {
		opacity: Math.min(pin * 1.5, 1) * (1 - pout),
		filter: `blur(${(blur * (1 - pin) + blur * pout).toFixed(2)}px)`,
		transform: `translateY(${(rise * (1 - pin)).toFixed(2)}px)`,
	};
};
const springIn = (f: number, at: number, fps: number, damping = 14) =>
	spring({frame: f - at, fps, config: {damping, stiffness: 120, mass: 0.9}});

// 0 = light, 1 = dark: the board goes dark at the theme switch, the film follows; back to light
// when the runner (its own, light window) opens.
const darkness = (f: number, P: Props) => {
	const sw = fr(TL.theme[0]) + fr(P.ops.marks['theme-dark'] - themeIn(P));
	const back = fr(TL.pill[1]) - 4;
	return interpolate(f, [sw - 3, sw + 9, back - 5, back + 5], [0, 1, 1, 0], {...CLAMP, easing: INOUT});
};
const themeIn = (P: Props) => P.ops.marks['theme-dark'] - 1.4;

// ---------------------------------------------------------------- background
// A fine grid and two soft iris glows; they drift and breathe slower than the cards move.
const Backdrop: React.FC<{dark: number}> = ({dark}) => {
	const f = useCurrentFrame();
	const t = f / FPS;
	const bg = mix(C.canvas, C.darkCanvas, dark);
	const line = `rgba(${dark > 0.5 ? '241,239,233' : '27,26,23'},${(0.045 + dark * 0.0).toFixed(3)})`;
	const gs = 1 + 0.03 * Math.sin(t / 8);
	return (
		<AbsoluteFill style={{background: bg}}>
			<AbsoluteFill
				style={{
					background: [
						`radial-gradient(46% 58% at ${14 + Math.sin(t / 7) * 5}% ${104 + Math.cos(t / 9) * 3}%, rgba(91,63,214,${(0.16 + dark * 0.1).toFixed(3)}), rgba(91,63,214,0) 72%)`,
						`radial-gradient(38% 48% at ${90 + Math.sin(t / 9) * 4}% ${-6 + Math.sin(t / 6) * 3}%, rgba(141,120,247,${(0.13 + dark * 0.08).toFixed(3)}), rgba(141,120,247,0) 70%)`,
						`radial-gradient(30% 40% at 60% 50%, rgba(255,255,255,${(0.35 * (1 - dark)).toFixed(3)}), rgba(255,255,255,0) 70%)`,
					].join(','),
				}}
			/>
			<AbsoluteFill
				style={{
					inset: -240,
					transform: `translate(${(-t * 5).toFixed(2)}px, ${(Math.sin(t / 6) * 8).toFixed(2)}px) scale(${gs.toFixed(4)})`,
					backgroundImage: `linear-gradient(${line} 1px, transparent 1px), linear-gradient(90deg, ${line} 1px, transparent 1px)`,
					backgroundSize: '72px 72px',
					maskImage: 'radial-gradient(75% 70% at 50% 50%, black 30%, transparent 100%)',
				}}
			/>
		</AbsoluteFill>
	);
};

// ---------------------------------------------------------------- sentence cards
type Word = {w: string; accent?: boolean};
const parse = (line: string): Word[] => line.split(' ').map((w) => (w.startsWith('*') ? {w: w.slice(1), accent: true} : {w}));

const Words: React.FC<{lines: string[]; starts: number[]; end: number; size: number; dark?: number; weight?: number; stagger?: number}> = ({
	lines,
	starts,
	end,
	size,
	dark = 0,
	weight = 600,
	stagger = 4,
}) => {
	const f = useCurrentFrame();
	let k = 0;
	const total = lines.reduce((n, l) => n + parse(l).length, 0);
	return (
		<div style={{fontFamily: SANS, fontWeight: weight, fontSize: size, letterSpacing: '-0.035em', lineHeight: 1.12, color: mix(C.ink, C.darkInk, dark), textAlign: 'center'}}>
			{lines.map((l, li) => (
				<div key={li} style={{whiteSpace: 'nowrap'}}>
					{parse(l).map((wd, wi, arr) => {
						const i = k++;
						const st = blurInOut(f, starts[li] + wi * stagger, end - (total - i) * 1.5, {inDur: 11, outDur: 9, blur: 18, rise: 0});
						return (
							<span key={wi} style={{display: 'inline-block', marginRight: wi < arr.length - 1 ? '0.26em' : 0, color: wd.accent ? (dark > 0.5 ? C.ring : C.accent) : undefined, ...st}}>
								{wd.w}
							</span>
						);
					})}
				</div>
			))}
		</div>
	);
};

// ---------------------------------------------------------------- floating cards
const shadow = (dark: number) =>
	dark > 0.5
		? '0 1px 2px rgba(0,0,0,0.3), 0 10px 28px rgba(0,0,0,0.35), 0 34px 90px rgba(0,0,0,0.45), 0 0 0 1px rgba(141,120,247,0.22), 0 0 80px rgba(141,120,247,0.10)'
		: '0 1px 2px rgba(27,26,23,0.06), 0 6px 16px rgba(27,26,23,0.07), 0 22px 54px rgba(27,26,23,0.10), 0 60px 120px rgba(56,40,140,0.10), 0 0 0 1px rgba(27,26,23,0.06)';

// A card centred at (cx, cy) of size w x h. Springs in out of a blur, leaves into a blur, pushes
// in slowly while it is on screen and floats a little.
const Float: React.FC<{
	f: number;
	enter: number;
	exit: number;
	cx: number;
	cy: number;
	w: number;
	h: number;
	push?: number;
	radius?: number;
	dark?: number;
	dim?: number;
	z?: number;
	children: React.ReactNode;
}> = ({f, enter, exit, cx, cy, w, h, push = 0.045, radius = 22, dark = 0, dim = 0, z = 1, children}) => {
	const {fps} = useVideoConfig();
	if (f < enter - 2 || f > exit + 1) return null;
	const sp = springIn(f, enter, fps, 15);
	const out = interpolate(f, [exit - 10, exit], [0, 1], {...CLAMP, easing: IN});
	const p = interpolate(f, [enter, exit], [0, 1], {...CLAMP, easing: Easing.inOut(Easing.sin)});
	const blur = 16 * (1 - interpolate(f, [enter, enter + 12], [0, 1], {...CLAMP, easing: OUT})) + 16 * out + dim * 7;
	const drift = Math.sin((f - enter) / 55) * 4;
	const s = (0.94 + 0.06 * sp) * (1 + push * p) * (1 - 0.03 * out);
	return (
		<div
			style={{
				position: 'absolute',
				left: cx - w / 2,
				top: cy - h / 2 + drift,
				width: w,
				height: h,
				zIndex: z,
				borderRadius: radius,
				overflow: 'hidden',
				background: mix(C.canvas, C.darkCanvas, dark),
				boxShadow: shadow(dark),
				opacity: Math.min(1, sp * 1.7) * (1 - out) * (1 - dim * 0.55),
				transform: `translateY(${((1 - sp) * 40).toFixed(2)}px) scale(${s.toFixed(4)})`,
				filter: blur > 0.2 ? `blur(${blur.toFixed(2)}px)` : undefined,
			}}
		>
			{children}
		</div>
	);
};

// A crop of a clip filling its parent: `crop` is [x, y, w, h] in clip pixels, the parent is
// `boxW` wide. `from` is the timeline frame where the clip's `inSec` plays.
const Crop: React.FC<{clip: Clip; crop: number[]; boxW: number; from: number; inSec?: number; rate?: number; until?: number}> = ({clip, crop, boxW, from, inSec = 0, rate = 1, until}) => {
	const k = boxW / crop[2];
	const len = until ?? Math.round(((clip.dur - inSec) / rate) * FPS);
	return (
		<Sequence from={from} durationInFrames={Math.max(1, len)} layout="none">
			<OffthreadVideo
				src={staticFile(clip.src)}
				trimBefore={Math.round(inSec * FPS)}
				playbackRate={rate}
				muted
				style={{position: 'absolute', left: -crop[0] * k, top: -crop[1] * k, width: clip.w * k, height: clip.h * k, maxWidth: 'none'}}
			/>
		</Sequence>
	);
};

const Tag: React.FC<{f: number; a: number; b: number; dark: number}> = ({f, a, b, dark}) => (
	<div
		style={{
			position: 'absolute',
			left: 56,
			bottom: 44,
			fontFamily: MONO,
			fontSize: 19,
			color: dark > 0.5 ? C.darkMuted : C.muted,
			display: 'flex',
			alignItems: 'center',
			gap: 12,
			...blurInOut(f, a, b, {blur: 8, rise: 0, inDur: 14, outDur: 10}),
		}}
	>
		<span style={{width: 8, height: 8, borderRadius: 4, background: dark > 0.5 ? C.ring : C.accent, opacity: 0.8}} />
		Replay of an authored OpenUI Lang program
	</div>
);

// ---------------------------------------------------------------- beats
const Hook: React.FC = () => {
	const f = useCurrentFrame();
	const [a, b] = TL.hook.map(fr);
	const up = interpolate(f, [a + 46, a + 62], [0, 1], {...CLAMP, easing: INOUT});
	return (
		<AbsoluteFill style={{alignItems: 'center', justifyContent: 'center'}}>
			<div style={{transform: `translateY(${(-up * 62).toFixed(1)}px)`}}>
				<Words lines={['Agents answer in text.']} starts={[a + 12]} end={b} size={96} />
			</div>
			<div style={{position: 'absolute', top: H / 2 + 8, width: '100%', display: 'flex', justifyContent: 'center'}}>
				<Words lines={['OpenUI lets them answer with *an *interface.']} starts={[a + 62]} end={b} size={96} />
			</div>
		</AbsoluteFill>
	);
};

const Sales: React.FC<{P: Props}> = ({P}) => {
	const f = useCurrentFrame();
	const S = P.sales;
	const [a, b] = TL.sales.map(fr);
	const [ia, ib] = TL.inspector.map(fr);
	const [sa, sb] = TL.status.map(fr);
	// the generated surface: the hero card, on the right
	const vw = 1169;
	const vh = (S.view.h * vw) / S.view.w;
	const dim = interpolate(f, [sa, sa + 12, sb - 8, sb], [0, 1, 1, 0.6], CLAMP);
	// the source stream: a code card in front, on the left
	const sw = 490;
	const sh = (S.source.h * sw) / S.source.w;
	const iw = 515;
	const ih = (S.inspector.h * iw) / S.inspector.w;
	// the status bar: a wide strip, zoomed to 1:1 capture pixels, pans from the counters to "No problems"
	const stripW = 1500;
	const pan = interpolate(f, [sa + 30, sa + 50], [0, S.status.w - stripW - 10], {...CLAMP, easing: INOUT});
	return (
		<>
			<Float f={f} enter={a} exit={b} cx={1245} cy={H / 2} w={vw} h={vh} dim={dim} push={0.05}>
				<Crop clip={S.view} crop={[0, 0, S.view.w, S.view.h]} boxW={vw} from={a} inSec={S.marks['sales-start']} rate={TL.salesRate} />
			</Float>
			<Float f={f} enter={a + 8} exit={ia + 8} cx={395} cy={H / 2 + 40} w={sw} h={sh} radius={18} z={2} push={0.06}>
				<Crop clip={S.source} crop={[0, 0, S.source.w, S.source.h]} boxW={sw} from={a} inSec={S.marks['sales-start']} rate={TL.salesRate} />
			</Float>
			<Float f={f} enter={ia} exit={ib} cx={395} cy={H / 2 + 10} w={iw} h={ih} radius={18} z={2} push={0.05}>
				<Crop clip={S.inspector} crop={[0, 0, S.inspector.w, S.inspector.h]} boxW={iw} from={a} inSec={S.marks['sales-start']} rate={TL.salesRate} />
			</Float>
			<Float f={f} enter={sa} exit={sb} cx={W / 2} cy={H / 2 + 20} w={stripW} h={S.status.h} radius={16} z={3} push={0.03}>
				<div style={{position: 'absolute', inset: 0, transform: `translateX(${-pan}px)`}}>
					<Crop clip={S.status} crop={[0, 0, S.status.w, S.status.h]} boxW={S.status.w} from={a} inSec={S.marks['sales-start']} rate={TL.salesRate} />
				</div>
			</Float>
		</>
	);
};

// The incident board (Acknowledge), then light to dark and the narrowing window, one clip.
const Ops: React.FC<{P: Props}> = ({P}) => {
	const f = useCurrentFrame();
	const O = P.ops;
	const M = O.marks;
	const [a, b] = TL.ops.map(fr);
	const [ta, tb] = TL.theme.map(fr);
	const tin = themeIn(P);
	const dark = darkness(f, P);
	// the alert list and the latency chart, pushed in towards the button while the pointer travels
	const al = O.alerts;
	const pad = 46;
	const crop = [O.kpis[0] - pad, al[1] - pad, al[0] + al[2] - O.kpis[0] + 2 * pad, al[3] + 2 * pad];
	const k = 1130 / crop[2];
	const cw = crop[2] * k;
	const ch = crop[3] * k;
	const toAck = interpolate(f, [a + fr(M['ops-glide']), a + fr(M['ops-press'])], [0, 1], {...CLAMP, easing: INOUT});
	const ackX = (O.ack[0] + O.ack[2] / 2 - crop[0]) / crop[2];
	const ackY = (O.ack[1] + O.ack[3] / 2 - crop[1]) / crop[3];
	const zoom = 1 + 0.045 * toAck - 0.045 * interpolate(f, [a + fr(M['ops-acked']) + 30, a + fr(M['ops-acked']) + 60], [0, 1], {...CLAMP, easing: INOUT});
	// theme + size: same card; after the switch it eases out to the whole surface (the board
	// scrolls to the top), then its width follows the window (logged per step)
	const tf = (x: number) => ta + fr(x - tin);
	const widen = interpolate(f, [tf(M['theme-end']) - 4, tf(M['size-start'])], [0, 1], {...CLAMP, easing: INOUT});
	const tsec = (f - ta) / FPS + tin;
	let sw = O.clip.w;
	for (const s of O.sizes) if (s.t <= tsec - 0.05) sw = s.w;
	const full = [0, 0, Math.min(sw, O.clip.w) - 5, O.clip.h];
	const lerp = (x: number, y: number) => x + (y - x) * widen;
	const c2 = crop.map((v, i) => lerp(v, full[i]));
	const k2 = lerp(k, 1120 / O.clip.w);
	// the pulse of the cross-blur at the switch
	const swF = tf(M['theme-dark']);
	const pulse = interpolate(f, [swF - 5, swF, swF + 9], [0, 1, 0], CLAMP);
	return (
		<>
			<Float f={f} enter={a} exit={b + 4} cx={W / 2} cy={H / 2} w={cw} h={ch} push={0.04}>
				<div style={{position: 'absolute', inset: 0, transform: `scale(${zoom.toFixed(4)})`, transformOrigin: `${((0.35 + ackX * 0.5) * 100).toFixed(1)}% ${(ackY * 100).toFixed(1)}%`}}>
					<Crop clip={O.clip} crop={crop} boxW={cw} from={a} inSec={0} until={b - a + 6} />
				</div>
			</Float>
			<Float f={f} enter={ta} exit={tb} cx={W / 2} cy={H / 2} w={c2[2] * k2} h={c2[3] * k2} dark={dark} push={0.02}>
				<div style={{position: 'absolute', inset: 0, filter: pulse > 0.01 ? `blur(${(pulse * 14).toFixed(2)}px)` : undefined}}>
					<Crop clip={O.clip} crop={c2} boxW={c2[2] * k2} from={ta} inSec={tin} />
				</div>
			</Float>
		</>
	);
};

const Pill: React.FC<{dark: number}> = ({dark}) => {
	const f = useCurrentFrame();
	const {fps} = useVideoConfig();
	const [a, b] = TL.pill.map(fr);
	const press = b - 22;
	const sp = springIn(f, a, fps, 16);
	const down = f >= press ? Math.sin(Math.min(1, (f - press) / 9) * Math.PI) : 0;
	const up = interpolate(f, [b - 14, b], [0, 1], {...CLAMP, easing: IN});
	const ink = mix(C.ink, C.darkInk, dark);
	const muted = mix(C.muted, C.darkMuted, dark);
	const cmd: [string, string][] = [
		['openui-gtk-run', ink],
		[' sales-dashboard.oui', ink],
		[' --mcp', muted],
		[' "sales-mcp --db demo.db"', dark > 0.5 ? C.ring : C.accent],
	];
	return (
		<div
			style={{
				position: 'absolute',
				left: W / 2,
				top: H / 2 - 46,
				transform: `translateX(-50%) translateY(${((1 - sp) * 30 - up * 40).toFixed(1)}px) scale(${(0.95 + 0.05 * sp - 0.03 * down).toFixed(4)})`,
				opacity: Math.min(1, sp * 1.6) * (1 - up),
				filter: `blur(${(12 * (1 - Math.min(1, sp * 1.2)) + 14 * up).toFixed(2)}px)`,
				padding: '26px 40px',
				borderRadius: 999,
				background: dark > 0.5 ? '#211f1c' : '#ffffff',
				boxShadow: shadow(dark),
				fontFamily: MONO,
				fontSize: 34,
				whiteSpace: 'nowrap',
			}}
		>
			<span style={{color: muted}}>$ </span>
			{cmd.map(([t, c], i) => (
				<span key={i} style={{color: c, ...blurInOut(f, a + 6 + i * 5, b + 20, {blur: 10, rise: 0, inDur: 10})}}>
					{t}
				</span>
			))}
		</div>
	);
};

const Runner: React.FC<{P: Props}> = ({P}) => {
	const f = useCurrentFrame();
	const R = P.runner.clip;
	const [a, b] = TL.runner.map(fr);
	// the top of the window: the live-data line and the KPI grid
	const crop = [0, 0, R.w, Math.round(R.w * 0.66)];
	const k = 1160 / crop[2];
	return (
		<>
			<Float f={f} enter={a} exit={b} cx={W / 2} cy={H / 2} w={crop[2] * k} h={crop[3] * k} push={0.06}>
				<Crop clip={R} crop={crop} boxW={crop[2] * k} from={a} />
			</Float>
		</>
	);
};

const Live: React.FC<{P: Props}> = ({P}) => {
	const f = useCurrentFrame();
	const L = P.live;
	const [a, b] = TL.live.map(fr);
	const cut = a + fr(2.7);
	const wide = [0, 0, L.w, L.h];
	const kw = 1240 / L.w;
	const narrow = [0, 0, 896, L.h - 20];
	const kn = 820 / L.h;
	return (
		<>
			<Float f={f} enter={a} exit={cut + 6} cx={W / 2} cy={H / 2} w={L.w * kw} h={L.h * kw} push={0.05}>
				<Crop clip={L} crop={wide} boxW={L.w * kw} from={a} until={cut - a + 8} />
			</Float>
			<Float f={f} enter={cut - 2} exit={b} cx={W / 2} cy={H / 2} w={narrow[2] * kn} h={narrow[3] * kn} push={0.04}>
				<Crop clip={L} crop={narrow} boxW={narrow[2] * kn} from={cut - 2} inSec={4.62} rate={0.55} />
			</Float>
		</>
	);
};

const Logo: React.FC = () => {
	const f = useCurrentFrame();
	const [a, b] = TL.logo.map(fr);
	const line = interpolate(f, [a + 18, a + 44], [0, 1], {...CLAMP, easing: OUT});
	const fade = interpolate(f, [b - 18, b], [0, 1], {...CLAMP, easing: IN});
	return (
		<AbsoluteFill style={{alignItems: 'center', justifyContent: 'center', opacity: 1 - fade}}>
			<div style={{display: 'flex', flexDirection: 'column', alignItems: 'center', gap: 0, marginTop: -40}}>
				<Words lines={['openui-gtk']} starts={[a + 4]} end={b + 30} size={140} weight={700} stagger={0} />
				<div style={{height: 5, width: 520 * line, background: C.accent, borderRadius: 3, marginTop: 14, opacity: 0.9}} />
				<div style={{marginTop: 34}}>
					<Words lines={['Native GTK4 renderer for OpenUI Lang']} starts={[a + 22]} end={b + 30} size={46} weight={500} stagger={3} />
				</div>
				<div style={{marginTop: 64, fontFamily: MONO, fontSize: 30, color: C.muted, textAlign: 'center', lineHeight: 1.6}}>
					<div style={blurInOut(f, a + 40, b + 30, {blur: 10})}>github.com/yigitcankzl/openui-gtk</div>
					<div style={{color: C.accent, ...blurInOut(f, a + 48, b + 30, {blur: 10})}}>openui-gtk.yigitcankzl.dev</div>
				</div>
			</div>
		</AbsoluteFill>
	);
};

// ---------------------------------------------------------------- the film
export const Story: React.FC<Props> = (P) => {
	useFonts();
	const f = useCurrentFrame();
	const dark = darkness(f, P);
	return (
		<AbsoluteFill style={{background: C.canvas}}>
			<Backdrop dark={dark} />
			{f < fr(TL.hook[1]) + 2 ? <Hook /> : null}
			{f >= fr(TL.sales[0]) - 2 && f <= fr(TL.sales[1]) + 2 ? <Sales P={P} /> : null}
			{f >= fr(TL.ops[0]) - 2 && f <= fr(TL.theme[1]) + 2 ? <Ops P={P} /> : null}
			{f >= fr(TL.pill[0]) - 2 && f <= fr(TL.pill[1]) + 22 ? <Pill dark={dark} /> : null}
			{f >= fr(TL.runner[0]) - 2 && f <= fr(TL.runner[1]) + 2 ? <Runner P={P} /> : null}
			{f >= fr(TL.live[0]) - 2 && f <= fr(TL.live[1]) + 2 ? <Live P={P} /> : null}
			{f >= fr(TL.logo[0]) - 2 ? <Logo /> : null}
			<Tag f={f} a={fr(TL.sales[0]) + 10} b={fr(TL.theme[1])} dark={dark} />
			<Tag f={f} a={fr(TL.live[0]) + 10} b={fr(TL.live[1])} dark={0} />
		</AbsoluteFill>
	);
};
