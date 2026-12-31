<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import type { CoverPalette } from '../colorExtract';
  import type { LyricsLine, Track } from '../types';

  interface Props {
    track: Track | null;
    lines: LyricsLine[];
    palette: CoverPalette;
    isPlaying: boolean;
    positionSec: number;
    beatEnergy?: number;
    syncOffsetMs?: number;
  }

  let {
    track,
    lines,
    palette,
    isPlaying,
    positionSec,
    beatEnergy = 0,
    syncOffsetMs = 0,
  }: Props = $props();

  let rootEl = $state<HTMLDivElement | null>(null);
  let stageEl = $state<HTMLDivElement | null>(null);
  let lightEl = $state<HTMLCanvasElement | null>(null);
  let tickerEl = $state<HTMLDivElement | null>(null);

  // --- Exact Kinetic Lyrics engine state ---
  let W = 1920;
  let H = 1080;
  let RNG: (() => number) | null = null;
  const RR = () => (RNG ? RNG() : Math.random());
  const rnd = (a: number, b: number) => a + RR() * (b - a);
  const pick = <T,>(a: T[]): T => {
    const fb = S.fontBias as 'calm' | 'intense' | null;
    if (fb && a.length > 1 && typeof a[0] === 'string' && a[0].startsWith('f-')) {
      const w = a.map((f) => FONT_W[fb][f as unknown as string] ?? 1);
      const t = w.reduce((x, y) => x + y, 0);
      let r = RR() * t;
      for (let i = 0; i < a.length; i++) {
        r -= w[i];
        if (r <= 0) return a[i];
      }
      return a[a.length - 1];
    }
    return a[Math.floor(RR() * a.length)];
  };

  const FONT_W: Record<'calm' | 'intense', Record<string, number>> = {
    calm: { 'f-serif': 3, 'f-mono': 2, 'f-cond': 2, 'f-black': 0.6, 'f-impact': 0.3 },
    intense: { 'f-impact': 3, 'f-black': 2.5, 'f-cond': 2, 'f-serif': 0.4, 'f-mono': 0.5 },
  };

  const hashStr = (t: string) => {
    let h = 2166136261;
    for (const c of t) h = Math.imul(h ^ c.charCodeAt(0), 16777619);
    return h >>> 0;
  };
  const seeded = (seed: number) => () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const shuffle = <T,>(a: T[]): T[] => {
    for (let i = a.length - 1; i > 0; i--) {
      const j = Math.floor(RR() * (i + 1));
      [a[i], a[j]] = [a[j], a[i]];
    }
    return a;
  };
  const T = (x: number, y: number, r = 0, s = 1) =>
    `translate(${x}px,${y}px) translate(-50%,-50%) rotate(${r}deg) scale(${s})`;
  const upr = (d: number) => {
    d = (((d + 180) % 360) + 360) % 360 - 180;
    return Math.abs(d) > 90 ? d + (d > 0 ? -180 : 180) : d;
  };

  interface SecInfo {
    type: 'verse' | 'pre' | 'chorus' | 'bridge';
    num: number;
    i: number;
    n: number;
    start: number;
    end: number;
  }

  interface PrepLine {
    t: number;
    text: string;
    wt?: number[] | null;
    inst?: boolean;
    adlib?: string | null;
    adlibOnly?: boolean;
    chorus?: boolean;
    rep?: number;
    sec?: SecInfo;
  }

  interface UnitSpec {
    ids?: number[];
    deco?: boolean;
    text?: string;
    font: string;
    fs: number;
    fs0?: number;
    x: number;
    y: number;
    r?: number;
    op?: number;
    mods?: string;
    theta?: number;
    w?: number;
    h?: number;
    sm?: boolean;
    from: { x: number; y: number; r: number; s: number; ex?: string; id?: string };
  }

  const S: any = {
    title: '',
    artist: '',
    playing: false,
    basePos: 0,
    baseT: performance.now(),
    lines: [] as PrepLine[],
    idx: -99,
    lastComp: '',
    prevLay: '',
    lastTheme: '',
    cur: null as any,
    layout: 'auto',
    theme: 'mixed',
    chaos: 0.35,
    carry: true,
    choreo: true,
    moodOn: true,
    moodNow: 0.5,
    fontBias: null as 'calm' | 'intense' | null,
    camMode: 'auto',
    camAmt: 50,
    react: 0.75,
    flashes: true,
    low: false,
    sec: null as SecInfo | null,
    region: null as any,
    scene: { x: 0, y: 0, w: 1920, h: 1080 },
    carryFrom: null as any,
    lineCtx: null as any,
    pathLine: null as any,
    followZ: 0,
    camShot: 'follow',
    camTravel: null as any,
    canvasMove: null as any,
    dive: null as any,
    lastDiveT: null as number | null,
    lastCamLine: -99,
    fxAnim: false,
    fxBase: '0.28',
    fxGlow: '0.12',
    fxAimT: 0,
    fxLine: null as any,
    beat: 0,
    beatS: 0,
    exitFast: 1,
    accent: '#ff4d6d',
  };

  const CJK = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}]/u;
  const RTL = /[\p{Script=Arabic}\p{Script=Hebrew}]/u;
  const SEG =
    typeof Intl !== 'undefined' && (Intl as any).Segmenter
      ? new (Intl as any).Segmenter(undefined, { granularity: 'word' })
      : null;

  function tokenize(text: string): string[] {
    if (!CJK.test(text)) return text.split(/\s+/).filter(Boolean);
    const out: string[] = [];
    if (SEG) {
      for (const sg of SEG.segment(text)) {
        const t = String(sg.segment).trim();
        if (!t) continue;
        if (!sg.isWordLike && out.length && /^[\p{P}\p{S}]+$/u.test(t)) {
          out[out.length - 1] += t;
          continue;
        }
        out.push(t);
      }
    } else {
      for (const ch of text.replace(/\s+/g, '')) out.push(ch);
    }
    const m: string[] = [];
    for (const t of out) {
      if (m.length && m[m.length - 1].length < 2 && CJK.test(t) && t.length < 2) m[m.length - 1] += t;
      else m.push(t);
    }
    return m;
  }

  let measEl: HTMLSpanElement | null = null;
  function measure(text: string, font: string) {
    if (!measEl) return { w: Math.max(1, text.length * 52), h: 90 };
    measEl.className = font;
    measEl.textContent = text;
    return { w: Math.max(1, measEl.offsetWidth), h: Math.max(1, measEl.offsetHeight) };
  }

  function chunk(ids: number[], words: string[], max: number): number[][] {
    const rows: number[][] = [];
    let cur: number[] = [];
    let len = 0;
    for (const i of ids) {
      const l = words[i].length;
      if (cur.length && len + l > max) {
        rows.push(cur);
        cur = [];
        len = 0;
      }
      cur.push(i);
      len += l + 1;
    }
    if (cur.length) rows.push(cur);
    return rows;
  }

  const SMALL = new Set(
    (
      'a an the to of in on at by for and or but so if is am are was be i my me you your we our it its ' +
      "it's i'm i'll you're that this with from as up oh ooh yeah no do don't can just like " +
      'и в во на с со по к ко о об от до из за у над под при про для без но а да не ни то же бы ли ' +
      'я ты мы вы он она оно они мой твой наш ваш его её их это этот эта эти как что где кто когда'
    ).split(' '),
  );
  const isSmall = (w: string) => SMALL.has(w.toLowerCase().replace(/[^\p{L}']/gu, ''));

  // --- 38 Layouts + Stream ---
  const PHASES = ['right', 'down', 'diag', 'vert', 'wheel', 'wave', 'crescendo', 'rise', 'slam', 'arc'];
  const PH_VERT = ['down', 'vert', 'slam'];

  function compStream(words: string[]): UnitSpec[] {
    S.lastComp = 'stream';
    let P = ST.path;
    if (!P || !ST.live.length) {
      const h = hashStr((S.title || '') + '|path' + S.idx) >>> 0;
      P = ST.path = {
        x: 0,
        y: 0,
        phase: ['right', 'diag', 'right', 'down'][h % 4],
        n: 0,
        len: 2 + (h % 2),
        font: ['f-cond', 'f-impact', 'f-black'][(h >>> 3) % 3],
        lastWheel: -99,
        k: 0,
      };
    } else if (P.n >= P.len) {
      const h = hashStr(words.join(' ') + '|ph' + S.idx) >>> 0;
      const opts = PHASES.filter(
        (p) =>
          p !== P.phase &&
          !(p === 'wheel' && (S.idx - P.lastWheel < 10 || P.phase === 'vert')) &&
          !(p === 'slam' && (S.idx - (P.lastSlam ?? -99) < 6 || words.length > 4)) &&
          !((p === 'down' || p === 'vert') && words.length > 8) &&
          !(p === 'arc' && S.idx - (P.lastArc ?? -99) < 5),
      );
      const L = S.lines[S.idx];
      const nx = S.lines[S.idx + 1];
      const sec = L?.sec?.type;
      const nsec = nx?.sec?.type;
      const build = sec === 'pre' || (nsec === 'chorus' && sec !== 'chorus');
      const big = sec === 'chorus' || S.fontBias === 'intense';
      const calm = sec === 'verse' && S.fontBias === 'calm';
      const pref = build
        ? ['crescendo', 'rise']
        : big
          ? ['slam', 'diag', 'wave', 'crescendo']
          : calm
            ? ['wave', 'arc', 'down', 'right']
            : null;
      const pp = pref && opts.filter((p) => pref.includes(p));
      let np =
        pp && pp.length && ((h >>> 8) % 10) < 7
          ? pp[(h >>> 12) % pp.length]
          : opts[h % opts.length];
      if (np === 'slam' && words.length > 4) np = 'crescendo';
      const b = H * 0.15;
      const wasV = PH_VERT.includes(P.phase);
      const isV = PH_VERT.includes(np);
      if (isV) {
        P.y += b * 1.25;
        if (!wasV) P.x -= H * 0.3;
      } else {
        P.y += b * 0.9;
        if (P.phase === 'wheel' || P.phase === 'arc') P.y -= b * 0.9;
        if (wasV) P.x = Math.max(P.x, P.ex || P.x) + b * 0.4;
        if (np === 'rise') P.y += b * 1.2;
      }
      P.phase = np;
      P.n = 0;
      P.len = np === 'wheel' || np === 'arc' ? 1 : np === 'slam' ? 1 + ((h >>> 4) % 2) : 1 + ((h >>> 4) % 3);
      if (np === 'wheel') P.lastWheel = S.idx;
      if (np === 'slam') P.lastSlam = S.idx;
      if (np === 'arc') P.lastArc = S.idx;
    }
    P.n++;
    P.k++;
    if ((P.phase === 'wheel' || P.phase === 'arc') && P.n === 1) {
      P.x = Math.max(P.x, P.ex || P.x) + H * 0.15;
    }
    const font = P.font || 'f-black';
    const base = H * 0.15;
    const us: UnitSpec[] = [];
    const mm = words.map((w) => measure(w, font));
    let longest = 0;
    words.forEach((w, i) => {
      if (w.length > words[longest].length) longest = i;
    });
    const unit = (i: number, fs: number, x: number, y: number, r: number, mods: string, fx: number, fy: number): UnitSpec => ({
      ids: [i],
      font,
      fs,
      x,
      y,
      r,
      mods,
      from: { x: x + fx, y: y + fy, r, s: 1 },
    });
    const ph = P.phase;
    let wheel: any = null;
    if (ph === 'right') {
      let x = P.x;
      words.forEach((_, i) => {
        const fs = base * (i === longest ? 1.45 : 1);
        const ww = (mm[i].w * fs) / 100;
        us.push(unit(i, fs, x + ww / 2, P.y, 0, i === longest ? 'acc' : '', W * 0.08, 0));
        x += ww * (i === longest ? 1.12 : 1) + base * 0.32;
      });
      P.x = x + base * 0.25;
    } else if (ph === 'down') {
      let y = P.y;
      words.forEach((_, i) => {
        const fs = Math.min(H * 0.2, ((W * 0.3) / mm[i].w) * 100);
        const ww = (mm[i].w * fs) / 100;
        const hh = (mm[i].h * fs) / 100;
        us.push(unit(i, fs, P.x + ww / 2, y + hh * 0.42, 0, i === longest ? 'acc' : i % 3 === 2 ? 'outline' : '', 0, H * 0.08));
        y += hh * 0.84;
      });
      P.y = y + base * 0.1;
    } else if (ph === 'diag') {
      let x = P.x;
      let y = P.y;
      words.forEach((_, i) => {
        const fs = base * (i === longest ? 1.3 : 1);
        const ww = (mm[i].w * fs) / 100;
        const hh = (mm[i].h * fs) / 100;
        us.push(unit(i, fs, x + ww / 2, y, 0, i === longest ? 'acc' : '', W * 0.05, H * 0.05));
        x += ww * (i === longest ? 0.75 : 0.66) + base * 0.18;
        y += hh * 0.74;
      });
      P.x = x;
      P.y = y;
    } else if (ph === 'vert') {
      let y = P.y;
      words.forEach((_, i) => {
        const fs = base * (i === longest ? 1.35 : 1.05);
        const ww = (mm[i].w * fs) / 100;
        us.push(unit(i, fs, P.x, y + ww / 2, 90, i === longest ? 'acc' : '', 0, H * 0.1));
        y += ww + base * 0.3;
      });
      P.y = y + base * 0.2;
    } else if (ph === 'wave') {
      let x = P.x;
      let a = P.wv || 0;
      const amp = H * 0.11;
      words.forEach((_, i) => {
        const fs = base * (i === longest ? 1.3 : 0.95);
        const ww = (mm[i].w * fs) / 100;
        const mid = a + ww / (base * 2.2);
        const y = P.y + Math.sin(mid) * amp;
        const sl = ((Math.atan((Math.cos(mid) * amp) / (base * 2.2)) * 180) / Math.PI) * 0.7;
        us.push(unit(i, fs, x + ww / 2, y, sl, i === longest ? 'acc' : '', 0, H * 0.08));
        x += ww * 1.06 + base * 0.42;
        a += (ww * 1.06 + base * 0.42) / (base * 2.2);
      });
      P.x = x + base * 0.2;
      P.wv = a;
    } else if (ph === 'crescendo') {
      let x = P.x;
      const n = words.length;
      words.forEach((_, i) => {
        const fs = base * (0.55 + 1.35 * (n > 1 ? i / (n - 1) : 1));
        const ww = (mm[i].w * fs) / 100;
        const hh = (mm[i].h * fs) / 100;
        us.push(unit(i, fs, x + ww / 2, P.y + base * 0.45 - hh * 0.45, 0, i === n - 1 ? 'acc' : '', W * 0.04, 0));
        x += ww + fs * 0.22;
      });
      P.x = x + base * 0.3;
    } else if (ph === 'rise') {
      let x = P.x;
      let y = P.y;
      words.forEach((_, i) => {
        const fs = base * (i === longest ? 1.3 : 1);
        const ww = (mm[i].w * fs) / 100;
        const hh = (mm[i].h * fs) / 100;
        us.push(unit(i, fs, x + ww / 2, y, 0, i === longest ? 'acc' : '', 0, H * 0.06));
        x += ww * (i === longest ? 0.75 : 0.66) + base * 0.18;
        y -= hh * 0.74;
      });
      P.x = x;
      P.y = y;
    } else if (ph === 'slam') {
      let y = P.y;
      words.forEach((_, i) => {
        const fs = Math.min(H * 0.34, ((W * 0.6) / mm[i].w) * 100);
        const ww = (mm[i].w * fs) / 100;
        const hh = (mm[i].h * fs) / 100;
        us.push(unit(i, fs, P.x + ww / 2, y + hh * 0.42, 0, i % 2 ? 'outline' : 'acc', 0, -H * 0.05));
        y += hh * 0.86;
      });
      P.y = y + base * 0.1;
    } else if (ph === 'arc') {
      let fs = base * 0.95;
      let arc = words.reduce((a, _, i) => a + (mm[i].w * fs) / 100 * (i === longest ? 1.12 : 1) + fs * 0.6, 0);
      let R = Math.max(H * 0.3, arc / (Math.PI * 0.92));
      if (R > H * 0.55) {
        fs *= (H * 0.55) / R;
        arc *= (H * 0.55) / R;
        R = H * 0.55;
      }
      const cx = P.x + R;
      const cy = P.y + R * 0.35;
      let th = Math.PI + (Math.PI - arc / R) / 2;
      words.forEach((_, i) => {
        const ww = ((mm[i].w * fs) / 100) * (i === longest ? 1.12 : 1);
        const step = (ww + fs * 0.6) / R;
        th += step / 2;
        const t = th;
        th += step / 2;
        us.push(unit(i, fs, cx + R * Math.cos(t), cy + R * Math.sin(t), (t * 180) / Math.PI + 90, i === longest ? 'acc' : '', 0, H * 0.05));
      });
      P.x = cx + R + base * 0.5;
      P.y = cy;
    } else {
      let fs = base * 0.95;
      const arc = words.reduce((a, _, i) => a + (mm[i].w * fs) / 100 + fs * 0.45, 0);
      let R = Math.max(H * 0.26, arc / (2 * Math.PI * 0.82));
      if (R > H * 0.4) {
        fs *= (H * 0.4) / R;
        R = H * 0.4;
      }
      const cx = P.x + R;
      const cy = P.y;
      let th = -Math.PI / 2;
      wheel = { cx, cy, R };
      words.forEach((_, i) => {
        const ww = (mm[i].w * fs) / 100;
        const step = (ww + fs * 0.45) / R;
        th += step / 2;
        const t = th;
        th += step / 2;
        const u = unit(i, fs, cx + R * Math.cos(t), cy + R * Math.sin(t), (t * 180) / Math.PI + 90, i === longest ? 'acc' : '', 0, 0);
        u.theta = (t * 180) / Math.PI;
        us.push(u);
      });
      P.x = cx + R + base * 0.6;
      P.y = cy;
    }
    P.ex = Math.max(
      P.ex || -1e9,
      ...us.map((u) => u.x + (u.r === 90 ? u.fs * 0.5 : (measure(words[u.ids![0]], font).w * u.fs) / 200)),
    );
    let ox = 1e9;
    let oy = 1e9;
    for (const u of us) {
      ox = Math.min(ox, u.x);
      oy = Math.min(oy, u.y);
    }
    ox = Math.round(ox - W * 0.15);
    oy = Math.round(oy - H * 0.15);
    for (const u of us) {
      u.x -= ox;
      u.y -= oy;
      u.from.x -= ox;
      u.from.y -= oy;
    }
    if (wheel) {
      wheel.cx -= ox;
      wheel.cy -= oy;
    }
    S.pathLine = { phase: ph, wheel, ox, oy };
    return us;
  }

  function compStack(words: string[]): UnitSpec[] {
    const font = pick(['f-cond', 'f-impact', 'f-black']);
    const rows = chunk(
      words.map((_, i) => i),
      words,
      words.length > 6 ? 14 : 9,
    );
    const bw = W * rnd(0.48, 0.64);
    const us: UnitSpec[] = rows.map((r) => {
      const m = measure(r.map((i) => words[i]).join(' '), font);
      const fs = Math.min((100 * bw) / m.w, H * 0.34);
      return { ids: r, font, fs, w: (m.w * fs) / 100, h: (m.h * fs) / 100, x: 0, y: 0, from: { x: 0, y: 0, r: 0, s: 1 } };
    });
    let tot = us.reduce((a, u) => a + (u.h || 0), 0);
    const k = Math.min(1, (H * 0.78) / Math.max(1, tot));
    us.forEach((u) => {
      u.fs *= k;
      u.w = (u.w || 0) * k;
      u.h = (u.h || 0) * k;
    });
    tot *= k;
    const align = pick(['left', 'center', 'right']);
    const left = (W - bw * k) / 2;
    const acc = Math.floor(RR() * us.length);
    let y = (H - tot) / 2;
    us.forEach((u, i) => {
      u.y = y + (u.h || 0) / 2;
      y += u.h || 0;
      u.x = align === 'left' ? left + (u.w || 0) / 2 : align === 'right' ? left + bw * k - (u.w || 0) / 2 : W / 2;
      u.r = 0;
      u.mods = (i === acc ? 'acc ' : '') + (i % 2 && RR() < 0.6 ? 'outline' : '');
      const side = i % 2 ? 1 : -1;
      u.from = { x: u.x + side * W * 0.7, y: u.y, r: 0, s: 1 };
    });
    return us;
  }

  function compHero(words: string[]): UnitSpec[] {
    let hi = 0;
    words.forEach((w, i) => {
      if (w.length > words[hi].length) hi = i;
    });
    const font = pick(['f-impact', 'f-cond', 'f-black', 'f-serif']);
    const m = measure(words[hi], font);
    const fs = Math.min((100 * W * 0.84) / m.w, (100 * H * 0.5) / m.h);
    const h = (m.h * fs) / 100;
    const r = words.length > 4 ? pick([0, 0, -4, 4]) : pick([0, 0, -4, 4, -90]);
    const vert = r === -90;
    const fsv = vert ? Math.min(fs, (100 * H * 0.85) / m.w) : fs;
    const hx = W / 2;
    const us: UnitSpec[] = [
      {
        ids: [hi],
        font,
        fs: fsv,
        x: hx,
        y: H / 2,
        r,
        mods: pick(['', 'acc', 'outline', 'outline acc']),
        from: { x: hx, y: H / 2, r: r + rnd(-20, 20), s: 2.8 },
      },
    ];
    const sm = 'f-mono';
    const ids = words.map((_, i) => i);
    const before = ids.slice(0, hi);
    const after = ids.slice(hi + 1);
    const hw = (m.w * fs) / 100;
    const off = vert ? 0 : h / 2 + (Math.abs(Math.sin((r * Math.PI) / 180)) * hw) / 2;
    const vh = (m.h * fsv) / 100;
    const side = (grp: number[], dir: number) => {
      if (!grp.length) return;
      const mm = measure(grp.map((i) => words[i]).join(' '), sm);
      const f = Math.min(H * 0.045, (100 * W * 0.7) / mm.w);
      const sw = (mm.w * f) / 100;
      const y = vert ? H / 2 : H / 2 + dir * (off + f * 0.9);
      const x = vert ? W / 2 + dir * (vh / 2 + sw / 2 + W * 0.02) : W / 2;
      us.push({ ids: grp, font: sm, fs: f, x, y, r: 0, mods: '', from: { x, y: y + dir * 70, r: 0, s: 1 } });
    };
    side(before, -1);
    side(after, 1);
    return us;
  }

  function compScatter(words: string[]): UnitSpec[] {
    const cols = 3;
    const rows = 3;
    const cw = (W * 0.8) / cols;
    const ch = (H * 0.76) / rows;
    const cells = shuffle([...Array(9).keys()]);
    return words.map((w, i) => {
      const c = cells[i % 9];
      const cx = W * 0.1 + ((c % cols) + 0.5) * cw + rnd(-0.06, 0.06) * cw;
      const cy = H * 0.12 + (Math.floor(c / cols) + 0.5) * ch + rnd(-0.05, 0.05) * ch;
      const r = pick([0, 0, 0, -90, 90, -7, 7]);
      const font = pick(['f-cond', 'f-serif', 'f-impact', 'f-black', 'f-mono']);
      const m = measure(w, font);
      const vert = Math.abs(r) === 90;
      const fs = Math.min((100 * (vert ? ch * 0.9 : cw * 0.88)) / m.w, (100 * (vert ? cw : ch) * 0.7) / m.h, H * 0.3);
      return {
        ids: [i],
        font,
        fs,
        x: cx,
        y: cy,
        r,
        mods: pick(['', '', 'outline', 'acc']),
        from: { x: cx + rnd(-120, 120), y: cy + rnd(-120, 120), r: r + rnd(-50, 50), s: 0 },
      };
    });
  }

  function compDiag(words: string[]): UnitSpec[] {
    const t = words.join(' ');
    const font = pick(['f-cond', 'f-impact', 'f-black']);
    const m = measure(t, font);
    const r = pick([-12, -8, 8, 12]);
    const fs = Math.min((100 * W * 0.95) / m.w, (100 * H * 0.26) / m.h);
    const rad = (r * Math.PI) / 180;
    const dx = Math.cos(rad) * W;
    const dy = Math.sin(rad) * W;
    const ox = ((-Math.sin(rad) * m.h * fs) / 100) * 1.02;
    const oy = ((Math.cos(rad) * m.h * fs) / 100) * 1.02;
    const us: UnitSpec[] = [
      { ids: words.map((_, i) => i), font, fs, x: W / 2, y: H / 2, r, mods: pick(['', 'acc']), from: { x: W / 2 - dx, y: H / 2 - dy, r, s: 1 } },
    ];
    for (const k of [-2, -1, 1, 2]) {
      us.push({
        deco: true,
        text: t,
        font,
        fs,
        x: W / 2 + k * ox,
        y: H / 2 + k * oy,
        r,
        op: 0.32 / Math.abs(k),
        mods: 'ghost',
        from: { x: W / 2 + k * ox + k * dx * 0.5, y: H / 2 + k * oy + k * dy * 0.5, r, s: 1 },
      });
    }
    return us;
  }

  function compCenter(words: string[]): UnitSpec[] {
    const f = pick(['f-cond', 'f-black']);
    const t = words.join(' ');
    const m = measure(t, f);
    const fs = Math.min((100 * W * 0.86) / m.w, (100 * H * 0.32) / m.h);
    if (fs < H * 0.07 && words.length > 3) return compStack(words);
    return [{ ids: words.map((_, i) => i), font: f, fs, x: W / 2, y: H / 2, r: 0, mods: '', from: { x: W / 2, y: H / 2, r: 0, s: 1 } }];
  }

  function compFlow(words: string[]): UnitSpec[] {
    const bigF = pick(['f-cond', 'f-black', 'f-impact']);
    const smF = pick(['f-serif', 'f-mono']);
    const maxW = W * 0.84;
    const lay = (base: number) => {
      const rows: { row: any[]; rw: number }[] = [];
      let row: any[] = [];
      let rw = 0;
      words.forEach((w, i) => {
        const sm = isSmall(w) && words.length > 2;
        const f = sm ? smF : bigF;
        const fs = sm ? base * 0.42 : base;
        const m = measure(w, f);
        const ww = (m.w * fs) / 100;
        const hh = (m.h * fs) / 100;
        const gap = base * 0.16;
        if (row.length && rw + gap + ww > maxW) {
          rows.push({ row, rw });
          row = [];
          rw = 0;
        }
        row.push({ i, f, fs, ww, hh });
        rw += (row.length > 1 ? gap : 0) + ww;
      });
      if (row.length) rows.push({ row, rw });
      return rows;
    };
    let base = H * 0.4;
    let rows = lay(base);
    for (let k = 0; k < 30; k++) {
      rows = lay(base);
      const th = rows.reduce((a, r) => a + Math.max(...r.row.map((x) => x.hh)), 0) * 1.02;
      if (th <= H * 0.8 && rows.every((r) => r.rw <= maxW)) break;
      base *= 0.9;
    }
    const tot = rows.reduce((a, r) => a + Math.max(...r.row.map((x) => x.hh)) * 1.02, 0);
    const us: UnitSpec[] = [];
    let y = (H - tot) / 2;
    let longest = -1;
    let lw = 0;
    words.forEach((w, i) => {
      if (!isSmall(w) && w.length > lw) {
        lw = w.length;
        longest = i;
      }
    });
    for (const r of rows) {
      const rh = Math.max(...r.row.map((x) => x.hh));
      let x = (W - r.rw) / 2;
      for (const c of r.row) {
        us.push({
          ids: [c.i],
          font: c.f,
          fs: c.fs,
          x: x + c.ww / 2,
          y: y + rh - c.hh / 2,
          r: 0,
          mods: c.i === longest ? 'acc' : '',
          from: { x: x + c.ww / 2, y: y + rh - c.hh / 2, r: 0, s: 1 },
        });
        x += c.ww + base * 0.16;
      }
      y += rh * 1.02;
    }
    return us;
  }

  function compStair(words: string[]): UnitSpec[] {
    const f = pick(['f-cond', 'f-black']);
    const n = words.length;
    const ms = words.map((w) => measure(w, f));
    const pad = Math.min(W, H) * 0.03;
    let fs = Math.min((100 * (H * 0.84 - pad * n)) / n / ms[0].h, H * 0.3);
    for (let k = 0; k < 30; k++) {
      const mw = (Math.max(...ms.map((m) => m.w)) * fs) / 100;
      if (mw <= W * 0.84 - (n - 1) * W * 0.03 && n * ((ms[0].h * fs) / 100 + pad) <= H * 0.86) break;
      fs *= 0.92;
    }
    const rowH = (ms[0].h * fs) / 100 + pad;
    const step = Math.max(0, (W * 0.84 - (Math.max(...ms.map((m) => m.w)) * fs) / 100) / Math.max(1, n - 1));
    const top = (H - rowH * n) / 2;
    return words.map((_, i) => {
      const ww = (ms[i].w * fs) / 100;
      const x = W * 0.08 + i * step + ww / 2;
      const y = top + rowH * (i + 0.5);
      return { ids: [i], font: f, fs, x, y, r: 0, mods: i % 2 ? 'outline' : i === n - 1 ? 'acc' : '', from: { x, y, r: 0, s: 1 } };
    });
  }

  function compColumn(words: string[]): UnitSpec[] {
    const f = pick(['f-cond', 'f-impact', 'f-black']);
    const colW = W * rnd(0.3, 0.42);
    const cx = pick([W * 0.3, W / 2, W * 0.7]);
    const us = words.map((_, i) => {
      const m = measure(words[i], f);
      const fs = (100 * colW) / m.w;
      return { ids: [i], font: f, fs, h: (m.h * fs) / 100 };
    });
    const pad = Math.min(W, H) * 0.025;
    let tot = us.reduce((a, u) => a + u.h + pad, 0);
    const k = Math.min(1, (H * 0.86) / Math.max(1, tot));
    us.forEach((u) => {
      u.fs *= k;
      u.h *= k;
    });
    tot = us.reduce((a, u) => a + u.h + pad, 0);
    let y = (H - tot) / 2;
    const maxH = Math.max(...us.map((q) => q.h));
    return us.map((u, i) => {
      const yy = y + u.h / 2 + pad / 2;
      y += u.h + pad;
      return {
        ids: u.ids,
        font: f,
        fs: u.fs,
        x: cx,
        y: yy,
        r: 0,
        mods: i % 3 === 1 ? 'outline' : u.h === maxH ? 'acc' : '',
        from: { x: cx, y: yy, r: 0, s: 1 },
      };
    });
  }

  function compSplit(words: string[]): UnitSpec[] {
    const h = Math.ceil(words.length / 2);
    const A = words.slice(0, h);
    const B = words.slice(h);
    const fa = pick(['f-serif', 'f-cond']);
    const fb = fa === 'f-serif' ? pick(['f-cond', 'f-black']) : 'f-serif';
    const ma = measure(A.join(' '), fa);
    const mb = measure(B.join(' '), fb);
    const fsa = Math.min((100 * W * 0.66) / ma.w, H * 0.3);
    const fsb = Math.min((100 * W * 0.66) / mb.w, H * 0.3);
    const wa = (ma.w * fsa) / 100;
    const wb = (mb.w * fsb) / 100;
    return [
      { ids: A.map((_, i) => i), font: fa, fs: fsa, x: W * 0.07 + wa / 2, y: H * 0.33, r: 0, mods: '', from: { x: W * 0.07 + wa / 2, y: H * 0.33, r: 0, s: 1 } },
      { ids: B.map((_, i) => i + h), font: fb, fs: fsb, x: W * 0.93 - wb / 2, y: H * 0.67, r: 0, mods: 'acc', from: { x: W * 0.93 - wb / 2, y: H * 0.67, r: 0, s: 1 } },
    ];
  }

  function compGrid(words: string[]): UnitSpec[] {
    const n = words.length;
    const cols = n <= 4 ? 2 : 3;
    const rows = Math.ceil(n / cols);
    const cw = (W * 0.84) / cols;
    const ch = (H * 0.8) / rows;
    const f = pick(['f-cond', 'f-black']);
    return words.map((w, i) => {
      const c = i % cols;
      const r = Math.floor(i / cols);
      const turned = i % 4 === 3 && w.length > 3;
      const m = measure(w, f);
      const fs = Math.min((100 * (turned ? ch : cw) * 0.86) / m.w, (100 * (turned ? cw : ch) * 0.72) / m.h);
      const x = W * 0.08 + (c + 0.5) * cw;
      const y = H * 0.1 + (r + 0.5) * ch;
      return { ids: [i], font: f, fs, x, y, r: turned ? -90 : 0, mods: i % 3 === 2 ? 'outline' : '', from: { x, y, r: turned ? -90 : 0, s: 1 } };
    });
  }

  function compZigzag(words: string[]): UnitSpec[] {
    const f = pick(['f-cond', 'f-black', 'f-impact']);
    const dir = pick([-90, 90]);
    const ms = words.map((w) => measure(w, f));
    const gap = 0.12;
    const foot = (fs: number) => {
      let w = 0;
      let h = 0;
      ms.forEach((m, i) => {
        const v = i % 2 === 1;
        w += ((v ? m.h : m.w) * fs) / 100 + (i ? gap * fs : 0);
        h = Math.max(h, ((v ? m.w : m.h) * fs) / 100);
      });
      return { w, h };
    };
    let fs = H * 0.5;
    for (let k = 0; k < 40; k++) {
      const F = foot(fs);
      if (F.w <= W * 0.88 && F.h <= H * 0.84) break;
      fs *= 0.92;
    }
    const F = foot(fs);
    let x = (W - F.w) / 2;
    return words.map((_, i) => {
      const v = i % 2 === 1;
      const m = ms[i];
      const fw = ((v ? m.h : m.w) * fs) / 100;
      const cx = x + fw / 2;
      x += fw + gap * fs;
      return { ids: [i], font: f, fs, x: cx, y: H / 2, r: v ? dir : 0, mods: v ? (i % 4 === 1 ? 'acc' : 'outline') : '', from: { x: cx, y: H / 2, r: v ? dir : 0, s: 1 } };
    });
  }

  function compCross(words: string[]): UnitSpec[] {
    let li = 0;
    words.forEach((w, i) => {
      if (w.length > words[li].length) li = i;
    });
    const sf = pick(['f-cond', 'f-impact']);
    const hf = pick(['f-serif', 'f-black', 'f-mono']);
    const dir = pick([-90, 90]);
    const sm = measure(words[li], sf);
    const sfs = Math.min((100 * H * 0.9) / sm.w, (100 * W * 0.22) / sm.h);
    const thick = (sm.h * sfs) / 100;
    const sx = W * pick([0.38, 0.5, 0.62]);
    const L = words.slice(0, li);
    const Rr = words.slice(li + 1);
    const side = (arr: string[], room: number) => {
      if (!arr.length) return 0;
      const m = measure(arr.join(' '), hf);
      return Math.min((100 * room) / m.w, (100 * H * 0.18) / m.h);
    };
    const roomL = sx - thick / 2 - W * 0.06;
    const roomR = W - (sx + thick / 2) - W * 0.06;
    const fl = side(L, roomL);
    const fr = side(Rr, roomR);
    const gap = W * 0.02;
    const us: UnitSpec[] = [{ ids: [li], font: sf, fs: sfs, x: sx, y: H / 2, r: dir, mods: 'acc', from: { x: sx, y: H / 2, r: dir, s: 1 } }];
    if (L.length) {
      const w = (measure(L.join(' '), hf).w * fl) / 100;
      const x = sx - thick / 2 - gap - w / 2;
      us.push({ ids: L.map((_, i) => i), font: hf, fs: fl, x, y: H / 2, r: 0, mods: '', from: { x, y: H / 2, r: 0, s: 1 } });
    }
    if (Rr.length) {
      const w = (measure(Rr.join(' '), hf).w * fr) / 100;
      const x = sx + thick / 2 + gap + w / 2;
      us.push({ ids: Rr.map((_, i) => i + li + 1), font: hf, fs: fr, x, y: H / 2, r: 0, mods: '', from: { x, y: H / 2, r: 0, s: 1 } });
    }
    return us;
  }

  function compFrame(words: string[]): UnitSpec[] {
    let li = 0;
    words.forEach((w, i) => {
      if (w.length > words[li].length) li = i;
    });
    const rest = words.map((_, i) => i).filter((i) => i !== li);
    const f = pick(['f-mono', 'f-cond']);
    const cf = pick(['f-black', 'f-serif', 'f-impact']);
    const mx = W * 0.06;
    const my = H * 0.07;
    const band = Math.min(W, H) * 0.1;
    const sides: number[][] = [[], [], [], []];
    rest.forEach((id, k) => sides[Math.min(3, Math.floor((k * 4) / rest.length))].push(id));
    const geo = [
      { x: W / 2, y: my + band / 2, r: 0, len: W - 2 * mx - 2 * band },
      { x: W - mx - band / 2, y: H / 2, r: 90, len: H - 2 * my - 2 * band },
      { x: W / 2, y: H - my - band / 2, r: 0, len: W - 2 * mx - 2 * band },
      { x: mx + band / 2, y: H / 2, r: -90, len: H - 2 * my - 2 * band },
    ];
    const us: UnitSpec[] = [];
    sides.forEach((ids, k) => {
      if (!ids.length) return;
      const t = ids.map((i) => words[i]).join(' ');
      const m = measure(t, f);
      const g = geo[k];
      const fs = Math.min((100 * g.len * 0.9) / m.w, (100 * band * 0.8) / m.h);
      us.push({ ids, font: f, fs, x: g.x, y: g.y, r: g.r, mods: k === 1 ? 'acc' : '', from: { x: g.x, y: g.y, r: g.r, s: 1 } });
    });
    const cm = measure(words[li], cf);
    const cfs = Math.min((100 * (W - 2 * mx - 2 * band) * 0.8) / cm.w, (100 * (H - 2 * my - 2 * band) * 0.75) / cm.h);
    us.push({ ids: [li], font: cf, fs: cfs, x: W / 2, y: H / 2, r: 0, mods: pick(['', 'outline']), from: { x: W / 2, y: H / 2, r: 0, s: 1 } });
    return us;
  }

  function compTower(words: string[]): UnitSpec[] {
    let li = 0;
    words.forEach((w, i) => {
      if (w.length > words[li].length) li = i;
    });
    const f = pick(['f-cond', 'f-impact']);
    const left = pick([true, false]);
    const m = measure(words[li], f);
    const fs = Math.min((100 * H * 0.92) / m.w, (100 * W * 0.24) / m.h);
    const thick = (m.h * fs) / 100;
    const tx = left ? W * 0.05 + thick / 2 : W * 0.95 - thick / 2;
    const us: UnitSpec[] = [{ ids: [li], font: f, fs, x: tx, y: H / 2, r: left ? -90 : 90, mods: 'acc', from: { x: tx, y: H / 2, r: left ? -90 : 90, s: 1 } }];
    const rest = words.map((_, i) => i).filter((i) => i !== li);
    if (!rest.length) return us;
    const rx0 = left ? tx + thick / 2 + W * 0.04 : W * 0.06;
    const rx1 = left ? W * 0.94 : tx - thick / 2 - W * 0.04;
    const rw = rx1 - rx0;
    const sub = rest.map((i) => words[i]);
    const w0 = W;
    const h0 = H;
    W = rw;
    H = h0 * 0.86;
    let st: UnitSpec[] = [];
    try {
      st = compStack(sub);
    } finally {
      W = w0;
      H = h0;
    }
    for (const u of st) {
      u.ids = u.ids!.map((k) => rest[k]);
      u.x += rx0;
      u.y += H * 0.07;
      u.from = { x: u.x, y: u.y, r: u.r || 0, s: 1 };
      us.push(u);
    }
    return us;
  }

  function compChaos(words: string[]): UnitSpec[] {
    const n = words.length;
    const cols = n <= 4 ? 2 : n <= 6 ? 3 : 4;
    const rows = Math.ceil(n / cols);
    const cw = (W * 0.86) / cols;
    const ch = (H * 0.82) / rows;
    const cells = shuffle([...Array(cols * rows).keys()]);
    return words.map((w, i) => {
      const c = cells[i];
      const r = pick([0, 0, 0, 90, -90, -7, 7]);
      const f = pick(['f-cond', 'f-serif', 'f-impact', 'f-black', 'f-mono']);
      const m = measure(w, f);
      const vert = Math.abs(r) === 90;
      const big = 0.55 + Math.min(0.45, w.length / 14);
      const fs = Math.min((100 * (vert ? ch : cw) * 0.92 * big) / m.w, (100 * (vert ? cw : ch) * 0.8 * big) / m.h);
      const x = W * 0.07 + ((c % cols) + 0.5) * cw;
      const y = H * 0.09 + (Math.floor(c / cols) + 0.5) * ch;
      return { ids: [i], font: f, fs, x, y, r, mods: pick(['', '', 'outline', 'acc']), from: { x, y, r, s: 1 } };
    });
  }

  function compArc(words: string[]): UnitSpec[] {
    const f = pick(['f-cond', 'f-black', 'f-impact']);
    const down = RR() < 0.35;
    const ms = words.map((w) => measure(w, f));
    const n = words.length;
    const span = (Math.min(100, 46 + n * 9) * Math.PI) / 180;
    const gap = 0.26;
    let fs = H * 0.42;
    let R = 1;
    let hh = 1;
    for (let k = 0; k < 50; k++) {
      hh = (ms[0].h * fs) / 100;
      const L = ms.reduce((a, m) => a + (m.w * fs) / 100, 0) + gap * fs * (n - 1);
      R = L / span;
      const ew = 2 * R * Math.sin(span / 2) + hh * 1.1;
      const eh = R * (1 - Math.cos(span / 2)) + hh * 1.5;
      if (ew <= W * 0.92 && eh <= H * 0.8) break;
      fs *= 0.95;
    }
    const eh = R * (1 - Math.cos(span / 2)) + hh;
    const top = (H - eh) / 2;
    const us: UnitSpec[] = [];
    const cy = down ? top + eh - hh / 2 - R : top + hh / 2 + R;
    let acc = -span / 2;
    let big = 0;
    ms.forEach((m, i) => {
      if (m.w > ms[big].w) big = i;
    });
    ms.forEach((m, i) => {
      const ww = (m.w * fs) / 100;
      const a = acc + ww / 2 / R;
      acc += (ww + gap * fs) / R;
      const x = W / 2 + R * Math.sin(a);
      const y = down ? cy + R * Math.cos(a) : cy - R * Math.cos(a);
      const r = ((down ? -a : a) * 180) / Math.PI;
      us.push({ ids: [i], font: f, fs, x, y, r, mods: i === big ? 'acc' : i % 3 === 1 ? 'outline' : '', from: { x: W / 2, y: cy, r: 0, s: 0.2 } });
    });
    return us;
  }

  function compPyramid(words: string[]): UnitSpec[] {
    const f = pick(['f-cond', 'f-black', 'f-impact']);
    const n = words.length;
    const sizes: number[] = [];
    let left = n;
    let k = 1;
    while (left > 0) {
      sizes.push(Math.min(k, left));
      left -= k;
      k++;
    }
    if (sizes.length > 1 && sizes[sizes.length - 1] < sizes[sizes.length - 2] - 1) {
      const l = sizes.pop()!;
      sizes[sizes.length - 1] += l;
    }
    const inv = RR() < 0.3;
    if (inv) sizes.reverse();
    const rows: number[][] = [];
    let i = 0;
    for (const z of sizes) {
      rows.push(words.slice(i, i + z).map((_, j) => i + j));
      i += z;
    }
    const R = rows.length;
    const us = rows.map((r, j) => {
      const t = r.map((q) => words[q]).join(' ');
      const m = measure(t, f);
      const frac = R > 1 ? (inv ? 1 - j / (R - 1) : j / (R - 1)) : 1;
      const tw = W * (0.34 + 0.58 * frac);
      const fs = Math.min((100 * tw) / m.w, (100 * H * 0.3) / m.h);
      return { ids: r, font: f, fs, w: (m.w * fs) / 100, h: (m.h * fs) / 100 };
    });
    let tot = us.reduce((a, u) => a + u.h, 0) * 1.04;
    const sc = Math.min(1, (H * 0.84) / Math.max(1, tot));
    us.forEach((u) => {
      u.fs *= sc;
      u.w *= sc;
      u.h *= sc;
    });
    tot *= sc;
    let y = (H - tot) / 2;
    const tip = inv ? R - 1 : 0;
    return us.map((u, j) => {
      const yy = y + u.h / 2;
      y += u.h * 1.04;
      return {
        ids: u.ids,
        font: u.font,
        fs: u.fs,
        x: W / 2,
        y: yy,
        r: 0,
        mods: j === tip ? 'acc' : j % 2 ? 'outline' : '',
        from: { x: W / 2, y: inv ? -H * 0.2 : H * 1.2, r: 0, s: 1 },
      };
    });
  }

  function compInitial(words: string[]): UnitSpec[] {
    const cf = pick(['f-serif', 'f-black', 'f-impact']);
    const ch = (words[0].match(/\p{L}|\p{N}/u) || [words[0][0]])[0];
    const cm = measure(ch, cf);
    const cfs = Math.min((100 * H * 0.86) / cm.h, (100 * W * 0.34) / cm.w);
    const cw = (cm.w * cfs) / 100;
    const left = RR() < 0.65;
    const cx = left ? W * 0.05 + cw / 2 : W * 0.95 - cw / 2;
    const us: UnitSpec[] = [{ deco: true, text: ch, font: cf, fs: cfs, x: cx, y: H / 2, r: 0, op: 0.9, mods: 'acc', from: { x: cx, y: H / 2, r: 0, s: 1.4 } }];
    const rx0 = left ? cx + cw / 2 + W * 0.04 : W * 0.05;
    const rx1 = left ? W * 0.95 : cx - cw / 2 - W * 0.04;
    const rw = rx1 - rx0;
    const w0 = W;
    const h0 = H;
    let st: UnitSpec[] = [];
    W = rw;
    H = h0 * 0.8;
    try {
      st = words.length <= 3 ? compStair(words) : compStack(words);
    } finally {
      W = w0;
      H = h0;
    }
    for (const u of st) {
      u.x += rx0;
      u.y += H * 0.1;
      u.from = { x: u.x, y: u.y, r: u.r || 0, s: 1 };
      u.mods = (u.mods || '').replace('acc', '').trim();
      us.push(u);
    }
    return us;
  }

  function compCaps(words: string[]): UnitSpec[] {
    const fa = pick(['f-black', 'f-impact', 'f-cond']);
    const fb = pick(['f-serif', 'f-mono']);
    const n = words.length;
    const pad = H * 0.012;
    const us = words.map((w, i) => {
      const sm = isSmall(w) && n > 2;
      const f = sm ? fb : i % 2 ? fb : fa;
      const m = measure(w, f);
      const tw = sm ? W * 0.22 : i % 2 ? W * 0.5 : W * 0.78;
      const fs = Math.min((100 * tw) / m.w, (100 * H * 0.34) / m.h);
      return { ids: [i], font: f, fs, w: (m.w * fs) / 100, h: (m.h * fs) / 100, sm };
    });
    let tot = us.reduce((a, u) => a + u.h + pad, 0);
    const k = Math.min(1, (H * 0.78) / Math.max(1, tot));
    us.forEach((u) => {
      u.fs *= k;
      u.w *= k;
      u.h *= k;
    });
    tot = us.reduce((a, u) => a + u.h + pad, 0);
    let y = (H - tot) / 2 - H * 0.03;
    let big = 0;
    us.forEach((u, i) => {
      if (u.fs * u.w > us[big].fs * us[big].w) big = i;
    });
    return us.map((u, i) => {
      const yy = y + u.h / 2;
      y += u.h + pad;
      const side = u.sm ? 0.5 : i % 2 ? 0.72 : 0.32;
      const x = Math.min(W * 0.95 - u.w / 2, Math.max(W * 0.05 + u.w / 2, W * side));
      return {
        ids: u.ids,
        font: u.font,
        fs: u.fs,
        x,
        y: yy,
        r: 0,
        mods: i === big ? 'acc' : u.font === fb && !u.sm ? '' : i % 3 === 2 ? 'outline' : '',
        from: { x: i % 2 ? W * 1.3 : -W * 0.3, y: yy, r: 0, s: 1 },
      };
    });
  }

  function compClimb(words: string[]): UnitSpec[] {
    const f = pick(['f-cond', 'f-black', 'f-impact']);
    const n = words.length;
    const ms = words.map((w) => measure(w, f));
    const mir = RR() < 0.4;
    const grow = (i: number) => 0.55 + (0.45 * i) / Math.max(1, n - 1);
    let fs = H * 0.3;
    for (let k = 0; k < 40; k++) {
      const mw = Math.max(...ms.map((m, i) => (m.w * fs * grow(i)) / 100));
      const th = ms.reduce((a, m, i) => a + (m.h * fs * grow(i)) / 100, 0) * 1.02;
      if (mw <= W * 0.62 && th <= H * 0.78) break;
      fs *= 0.93;
    }
    const hs = ms.map((m, i) => ((m.h * fs * grow(i)) / 100) * 1.02);
    const ws = ms.map((m, i) => (m.w * fs * grow(i)) / 100);
    const tot = hs.reduce((a, b) => a + b, 0);
    let y = (H - tot) / 2 - H * 0.03;
    return words.map((_, i) => {
      const t0 = n > 1 ? i / (n - 1) : 0.5;
      const t = mir ? 1 - t0 : t0;
      const x0 = W * 0.06 + ws[i] / 2;
      const x1 = W * 0.94 - ws[i] / 2;
      const x = x0 + (x1 - x0) * t;
      const yy = y + hs[i] / 2;
      y += hs[i];
      return {
        ids: [i],
        font: f,
        fs: fs * grow(i),
        x,
        y: yy,
        r: 0,
        mods: i === n - 1 ? 'acc' : i % 2 ? 'outline' : '',
        from: { x: x - W * 0.15, y: yy - H * 0.2, r: 0, s: 1 },
      };
    });
  }

  function compWave(words: string[]): UnitSpec[] {
    const f = pick(['f-cond', 'f-black', 'f-impact', 'f-serif']);
    const n = words.length;
    const ms = words.map((w) => measure(w, f));
    const gap = 0.42;
    const ph = rnd(0, Math.PI);
    let fs = H * 0.3;
    for (let k = 0; k < 40; k++) {
      const tw = ms.reduce((a, m) => a + (m.w * fs) / 100, 0) + gap * fs * (n - 1);
      if (tw <= W * 0.9 && (ms[0].h * fs) / 100 <= H * 0.3) break;
      fs *= 0.94;
    }
    const tw = ms.reduce((a, m) => a + (m.w * fs) / 100, 0) + gap * fs * (n - 1);
    const A = Math.min(H * 0.2, (H * 0.86 - (ms[0].h * fs) / 100) / 2);
    let x = (W - tw) / 2;
    let big = 0;
    ms.forEach((m, i) => {
      if (m.w > ms[big].w) big = i;
    });
    return words.map((_, i) => {
      const ww = (ms[i].w * fs) / 100;
      const cx = x + ww / 2;
      x += ww + gap * fs;
      const t = (cx / W) * Math.PI * 1.6 + ph;
      const y = H / 2 + A * Math.sin(t);
      const r = Math.cos(t) * 5;
      return { ids: [i], font: f, fs, x: cx, y, r, mods: i === big ? 'acc' : i % 3 === 2 ? 'outline' : '', from: { x: cx, y: y + (i % 2 ? H * 0.3 : -H * 0.3), r: 0, s: 1 } };
    });
  }

  function compSandwich(words: string[]): UnitSpec[] {
    const n = words.length;
    const bf = pick(['f-black', 'f-impact', 'f-cond']);
    const sf = pick(['f-mono', 'f-serif']);
    const big = (i: number, yf: number, fromY: number) => {
      const m = measure(words[i], bf);
      const fs = Math.min((100 * W * 0.84) / m.w, (100 * H * 0.34) / m.h);
      return { ids: [i], font: bf, fs, x: W / 2, y: H * yf, r: 0, h: (m.h * fs) / 100, mods: '', from: { x: W / 2, y: fromY, r: 0, s: 1 } };
    };
    const top = big(0, 0.25, -H * 0.3);
    const bot = big(n - 1, 0.75, H * 1.3);
    bot.mods = 'acc';
    const mid = words.map((_, i) => i).slice(1, -1);
    const room = H * 0.5 - (top.h + bot.h) / 2;
    const us: any[] = [top, bot];
    if (mid.length) {
      const rows = chunk(mid, words, 18);
      const rh = Math.max(H * 0.03, (room * 0.8) / rows.length);
      rows.forEach((r, j) => {
        const m = measure(r.map((i) => words[i]).join(' '), sf);
        const fs = Math.min((100 * W * 0.7) / m.w, (100 * rh * 0.9) / m.h);
        const y = H / 2 + (j - (rows.length - 1) / 2) * rh;
        us.push({ ids: r, font: sf, fs, x: W / 2, y, r: 0, mods: '', from: { x: W / 2, y, r: 0, s: 0 } });
      });
    }
    top.y = Math.min(top.y, H / 2 - room / 2 - top.h / 2 + top.h * 0.02);
    bot.y = Math.max(bot.y, H / 2 + room / 2 + bot.h / 2 - bot.h * 0.02);
    return us.map((u) => {
      delete u.h;
      return u;
    });
  }

  function compBillboard(words: string[]): UnitSpec[] {
    let k = 0;
    words.forEach((w, i) => {
      if ((!isSmall(w) && w.length > words[k].length) || isSmall(words[k])) k = i;
    });
    const df = pick(['f-black', 'f-impact']);
    const dm = measure(words[k], df);
    const dfs = Math.min((100 * W * 0.96) / dm.w, (100 * H * 0.7) / dm.h);
    const us: UnitSpec[] = [{ deco: true, text: words[k], font: df, fs: dfs, x: W / 2, y: H / 2, r: 0, op: 0.16, mods: 'outline', from: { x: W / 2, y: H / 2, r: 0, s: 1.15 } }];
    const w0 = W;
    const h0 = H;
    let st: UnitSpec[] = [];
    W = w0 * 0.86;
    H = h0 * 0.62;
    try {
      st = words.length <= 3 ? compCenter(words) : compStack(words);
    } finally {
      W = w0;
      H = h0;
    }
    for (const u of st) {
      u.x += W * 0.07;
      u.y += H * 0.19;
      u.from = { x: u.x, y: u.y, r: 0, s: 1 };
      us.push(u);
    }
    return us;
  }

  function compSpiral(words: string[]): UnitSpec[] {
    const f = pick(['f-cond', 'f-black', 'f-impact']);
    const ms = words.map((w) => measure(w, f));
    const n = words.length;
    const cx = W / 2;
    const cy = H / 2;
    const R0 = Math.min(W, H) * 0.36;
    const gap = 0.4;
    const sx = Math.min(1.3, (W * 0.4) / (Math.min(W, H) * 0.36));
    let fs = H * 0.16;
    let ok = false;
    for (let k = 0; k < 50 && !ok; k++) {
      let th = -Math.PI * 0.95;
      let R = R0;
      ok = true;
      for (const m of ms) {
        const ww = (m.w * fs) / 100 + gap * fs;
        th += ww / R;
        R = R0 * (1 - (0.42 * (th + Math.PI * 0.95)) / (Math.PI * 2));
        if (R < R0 * 0.4) ok = false;
      }
      if (!ok) fs *= 0.93;
    }
    let th = -Math.PI * 0.95;
    let R = R0;
    const us: UnitSpec[] = [];
    ms.forEach((m, i) => {
      const ww = (m.w * fs) / 100;
      const a = th + ww / 2 / R;
      th += (ww + gap * fs) / R;
      R = R0 * (1 - (0.42 * (th + Math.PI * 0.95)) / (Math.PI * 2));
      const rr = R0 * (1 - (0.42 * (a + Math.PI * 0.95)) / (Math.PI * 2));
      const x = cx + rr * Math.cos(a) * sx;
      const y = cy + rr * Math.sin(a);
      us.push({ ids: [i], font: f, fs, x, y, r: upr((a * 180) / Math.PI + 90), mods: i === n - 1 ? 'acc' : i % 3 === 1 ? 'outline' : '', from: { x: cx, y: cy, r: 0, s: 0.1 } });
    });
    return us;
  }

  function compCorner(words: string[]): UnitSpec[] {
    const f = pick(['f-cond', 'f-black', 'f-impact']);
    const n = words.length;
    const h = Math.ceil(n / 2);
    const A = words.map((_, i) => i).slice(0, h);
    const B = words.map((_, i) => i).slice(h);
    const ma = measure(A.map((i) => words[i]).join(' '), f);
    const fa = Math.min((100 * W * 0.72) / ma.w, (100 * H * 0.24) / ma.h);
    const ha = (ma.h * fa) / 100;
    const wa = (ma.w * fa) / 100;
    const us: UnitSpec[] = [{ ids: A, font: f, fs: fa, x: W * 0.05 + wa / 2, y: H * 0.07 + ha / 2, r: 0, mods: '', from: { x: -W * 0.3, y: H * 0.07 + ha / 2, r: 0, s: 1 } }];
    if (B.length) {
      const mb = measure(B.map((i) => words[i]).join(' '), f);
      const fb = Math.min((100 * (H * 0.88 - ha)) / mb.w, (100 * W * 0.2) / mb.h);
      const hb = (mb.h * fb) / 100;
      const wb = (mb.w * fb) / 100;
      us.push({ ids: B, font: f, fs: fb, x: W * 0.95 - hb / 2, y: H * 0.07 + ha + H * 0.03 + wb / 2, r: 90, mods: 'acc', from: { x: W * 0.95 - hb / 2, y: H * 1.3, r: 90, s: 1 } });
    }
    return us;
  }

  function compEcho(words: string[]): UnitSpec[] {
    const f = pick(['f-cond', 'f-black', 'f-impact']);
    const t = words.join(' ');
    const m = measure(t, f);
    const fs = Math.min((100 * W * 0.86) / m.w, (100 * H * 0.22) / m.h);
    const h = (m.h * fs) / 100;
    const us: UnitSpec[] = [];
    const y3 = H * 0.5 + h * 0.9;
    [
      [0.5, 0.22, 2.3],
      [0.72, 0.45, 1.25],
    ].forEach(([k, op, d]) => {
      us.push({ deco: true, text: t, font: f, fs: fs * k, x: W / 2, y: y3 - h * d, r: 0, op, mods: '', from: { x: W / 2, y: y3, r: 0, s: k } });
    });
    us.push({ ids: words.map((_, i) => i), font: f, fs, x: W / 2, y: y3, r: 0, mods: 'acc', from: { x: W / 2, y: H * 0.5, r: 0, s: 0.5 } });
    return us;
  }

  function compMirror(words: string[]): UnitSpec[] {
    const f = pick(['f-cond', 'f-black', 'f-serif', 'f-impact']);
    const t = words.join(' ');
    const m = measure(t, f);
    const fs = Math.min((100 * W * 0.86) / m.w, (100 * H * 0.3) / m.h);
    const h = (m.h * fs) / 100;
    const y = H * 0.42;
    return [
      { ids: words.map((_, i) => i), font: f, fs, x: W / 2, y, r: 0, mods: '', from: { x: W / 2, y: y - H * 0.2, r: 0, s: 1 } },
      { deco: true, text: t, font: f, fs, x: W / 2, y: y + h * 1.02, r: 0, op: 0.28, mods: 'mirror', from: { x: W / 2, y: y + h * 1.02 + H * 0.2, r: 0, s: 1 } },
    ];
  }

  function compQuote(words: string[]): UnitSpec[] {
    const f = 'f-serif';
    const rows = chunk(
      words.map((_, i) => i),
      words,
      words.length > 6 ? 16 : 12,
    );
    const qm = measure('“', f);
    const qfs = Math.min(H * 0.55, (100 * H * 0.5) / qm.h);
    const qw = (qm.w * qfs) / 100;
    const tw = W * 0.9 - 2 * qw;
    const us: UnitSpec[] = [];
    let tot = 0;
    const rs = rows.map((r) => {
      const m = measure(r.map((i) => words[i]).join(' '), f);
      const fs = Math.min((100 * tw) / m.w, (100 * H * 0.22) / m.h);
      tot += (m.h * fs) / 100;
      return { r, fs, h: (m.h * fs) / 100 };
    });
    const k = Math.min(1, (H * 0.66) / Math.max(1, tot));
    let y = (H - tot * k) / 2;
    rs.forEach((o, j) => {
      const hh = o.h * k;
      us.push({ ids: o.r, font: f, fs: o.fs * k, x: W / 2, y: y + hh / 2, r: 0, mods: j === rs.length - 1 ? 'acc' : '', from: { x: W / 2, y: y + hh / 2 + H * 0.05, r: 0, s: 1 } });
      y += hh;
    });
    us.push({ deco: true, text: '“', font: f, fs: qfs, x: W * 0.05 + qw / 2, y: H * 0.3, r: 0, op: 0.5, mods: 'acc', from: { x: W * 0.05 + qw / 2, y: H * 0.3, r: 0, s: 1.3 } });
    us.push({ deco: true, text: '”', font: f, fs: qfs, x: W * 0.95 - qw / 2, y: H * 0.72, r: 0, op: 0.5, mods: 'acc', from: { x: W * 0.95 - qw / 2, y: H * 0.72, r: 0, s: 1.3 } });
    return us;
  }

  function compTypewriter(words: string[]): UnitSpec[] {
    const f = 'f-mono';
    const rows = chunk(
      words.map((_, i) => i),
      words,
      14,
    );
    let fs = H * 0.14;
    for (let k = 0; k < 40; k++) {
      const mw = (Math.max(...rows.map((r) => measure(r.map((i) => words[i]).join(' '), f).w)) * fs) / 100;
      if (mw <= W * 0.78 && rows.length * fs * 1.25 <= H * 0.7) break;
      fs *= 0.93;
    }
    const lh = fs * 1.25;
    const top = (H - rows.length * lh) / 2;
    const x0 = W * 0.12;
    const us: UnitSpec[] = [];
    let lastEnd = 0;
    let lastY = 0;
    rows.forEach((r, j) => {
      const t = r.map((i) => words[i]).join(' ');
      const w = (measure(t, f).w * fs) / 100;
      const y = top + lh * (j + 0.5);
      us.push({ ids: r, font: f, fs, x: x0 + w / 2, y, r: 0, mods: j === rows.length - 1 ? 'acc' : '', from: { x: x0 + w / 2, y, r: 0, s: 1 } });
      lastEnd = x0 + w;
      lastY = y;
    });
    us.push({ deco: true, text: '▌', font: f, fs, x: lastEnd + fs * 0.45, y: lastY, r: 0, op: 0.8, mods: 'acc', from: { x: lastEnd + fs * 0.45, y: lastY, r: 0, s: 1 } });
    return us;
  }

  function compHeadline(words: string[]): UnitSpec[] {
    let k = 0;
    words.forEach((w, i) => {
      if ((!isSmall(w) && w.length > words[k].length) || isSmall(words[k])) k = i;
    });
    const before = words.map((_, i) => i).slice(0, k);
    const after = words.map((_, i) => i).slice(k + 1);
    const hf = pick(['f-black', 'f-impact', 'f-cond']);
    const hm = measure(words[k], hf);
    const hfs = Math.min((100 * W * 0.86) / hm.w, (100 * H * 0.42) / hm.h);
    const hh = (hm.h * hfs) / 100;
    const us: UnitSpec[] = [{ ids: [k], font: hf, fs: hfs, x: W / 2, y: H / 2, r: 0, mods: 'acc', from: { x: W / 2, y: H / 2, r: 0, s: 1.3 } }];
    const side = (ids: number[], dir: number, f: string) => {
      if (!ids.length) return;
      const m = measure(ids.map((i) => words[i]).join(' '), f);
      const fs = Math.min((100 * W * 0.7) / m.w, H * 0.07);
      const y = H / 2 + dir * (hh / 2 + fs * 0.95);
      us.push({ ids, font: f, fs, x: W / 2, y, r: 0, mods: '', from: { x: W / 2, y: y + dir * H * 0.1, r: 0, s: 1 } });
    };
    side(before, -1, 'f-mono');
    side(after, 1, 'f-serif');
    return us;
  }

  function compPillars(words: string[]): UnitSpec[] {
    const f = pick(['f-cond', 'f-black', 'f-impact']);
    const n = words.length;
    const h = Math.ceil(n / 2);
    const G = [words.map((_, i) => i).slice(0, h), words.map((_, i) => i).slice(h)].filter((g) => g.length);
    const us: UnitSpec[] = [];
    G.forEach((g, j) => {
      const m = measure(g.map((i) => words[i]).join(' '), f);
      const fs = Math.min((100 * H * 0.84) / m.w, (100 * W * 0.2) / m.h);
      const x = G.length > 1 ? W * (j ? 0.62 : 0.38) : W / 2;
      us.push({ ids: g, font: f, fs, x, y: H / 2, r: -90, mods: j ? 'acc' : 'outline', from: { x, y: j ? -H * 0.4 : H * 1.4, r: -90, s: 1 } });
    });
    return us;
  }

  function compBanners(words: string[]): UnitSpec[] {
    const f = pick(['f-cond', 'f-impact', 'f-black']);
    const n = words.length;
    const ms = words.map((w) => measure(w, f));
    const cw = (W * 0.86) / n;
    const fs = Math.min(...ms.map((m) => Math.min((100 * H * 0.78) / m.w, (100 * cw * 0.85) / m.h)));
    const maxLen = Math.max(...ms.map((m) => (m.w * fs) / 100));
    return words.map((_, i) => {
      const len = (ms[i].w * fs) / 100;
      const x = W * 0.07 + cw * (i + 0.5);
      const y = H * 0.08 + len / 2;
      return { ids: [i], font: f, fs, x, y, r: 90, mods: i % 2 ? 'outline' : len === maxLen ? 'acc' : '', from: { x, y: -len, r: 90, s: 1 } };
    });
  }

  function compFan(words: string[]): UnitSpec[] {
    const f = pick(['f-cond', 'f-black', 'f-impact']);
    const n = words.length;
    const ms = words.map((w) => measure(w, f));
    const ox = W / 2;
    const oy = H * 0.96;
    const spread = (Math.min(150, 30 + n * 20) * Math.PI) / 180;
    let fs = H * 0.2;
    const maxW = Math.max(...ms.map((m) => m.w));
    for (let k = 0; k < 40; k++) {
      if ((maxW * fs) / 100 + H * 0.12 + (ms[0].h * fs) / 100 <= Math.min(H * 0.84, W * 0.42)) break;
      fs *= 0.93;
    }
    const inner = H * 0.12;
    return words.map((_, i) => {
      const a = -Math.PI / 2 - spread / 2 + spread * (n > 1 ? i / (n - 1) : 0.5);
      const len = (ms[i].w * fs) / 100;
      const d = inner + len / 2;
      const x = ox + d * Math.cos(a);
      const y = oy + d * Math.sin(a);
      return { ids: [i], font: f, fs, x, y, r: upr((a * 180) / Math.PI), mods: i === n - 1 ? 'acc' : i % 2 ? 'outline' : '', from: { x: ox, y: oy, r: upr((a * 180) / Math.PI), s: 0.2 } };
    });
  }

  function compRansom(words: string[]): UnitSpec[] {
    const faces = ['f-cond', 'f-serif', 'f-impact', 'f-black', 'f-mono'];
    const maxW = W * 0.86;
    const cfg = words.map((w, i) => ({
      f: faces[(i * 3 + hashStr(w)) % faces.length],
      k: 0.6 + ((hashStr(w) >>> 3) % 50) / 100,
      r: ((hashStr(w) >>> 5) % 9) - 4,
    }));
    const lay = (base: number) => {
      const rows: { row: any[]; rw: number }[] = [];
      let row: any[] = [];
      let rw = 0;
      words.forEach((w, i) => {
        const c = cfg[i];
        const m = measure(w, c.f);
        const fs = base * c.k;
        const ww = (m.w * fs) / 100;
        const hh = (m.h * fs) / 100;
        const gap = base * 0.18;
        if (row.length && rw + gap + ww > maxW) {
          rows.push({ row, rw });
          row = [];
          rw = 0;
        }
        row.push({ i, c, fs, ww, hh });
        rw += (row.length > 1 ? gap : 0) + ww;
      });
      if (row.length) rows.push({ row, rw });
      return rows;
    };
    let base = H * 0.3;
    let rows = lay(base);
    for (let k = 0; k < 40; k++) {
      rows = lay(base);
      const th = rows.reduce((a, r) => a + Math.max(...r.row.map((x) => x.hh)) * 1.1, 0);
      if (th <= H * 0.78 && rows.every((r) => r.rw <= maxW)) break;
      base *= 0.92;
    }
    const tot = rows.reduce((a, r) => a + Math.max(...r.row.map((x) => x.hh)) * 1.1, 0);
    const us: UnitSpec[] = [];
    let y = (H - tot) / 2;
    for (const r of rows) {
      const rh = Math.max(...r.row.map((x) => x.hh)) * 1.1;
      let x = (W - r.rw) / 2;
      for (const c of r.row) {
        us.push({
          ids: [c.i],
          font: c.c.f,
          fs: c.fs,
          x: x + c.ww / 2,
          y: y + rh / 2,
          r: c.c.r,
          mods: c.i % 4 === 1 ? 'acc' : c.i % 4 === 3 ? 'outline' : '',
          from: { x: x + c.ww / 2, y: y + rh / 2, r: c.c.r * 4, s: 0 },
        });
        x += c.ww + base * 0.18;
      }
      y += rh;
    }
    return us;
  }

  function compTilt(words: string[]): UnitSpec[] {
    const st = compStack(words);
    st.forEach((u, i) => {
      u.r = i % 2 ? 3.5 : -3.5;
      u.fs *= 0.92;
      u.from = { x: u.x + (i % 2 ? W * 0.6 : -W * 0.6), y: u.y, r: u.r * 3, s: 1 };
    });
    return st;
  }

  function compBookends(words: string[]): UnitSpec[] {
    const n = words.length;
    const f = pick(['f-cond', 'f-impact']);
    const side = (i: number, left: boolean) => {
      const m = measure(words[i], f);
      const fs = Math.min((100 * H * 0.86) / m.w, (100 * W * 0.16) / m.h);
      const th = (m.h * fs) / 100;
      const x = left ? W * 0.04 + th / 2 : W * 0.96 - th / 2;
      return {
        u: { ids: [i], font: f, fs, x, y: H / 2, r: left ? -90 : 90, mods: left ? '' : 'acc', from: { x: left ? -W * 0.2 : W * 1.2, y: H / 2, r: left ? -90 : 90, s: 1 } } as UnitSpec,
        th,
      };
    };
    const a = side(0, true);
    const b = side(n - 1, false);
    const mid = words.map((_, i) => i).slice(1, -1);
    const us: UnitSpec[] = [a.u, b.u];
    if (mid.length) {
      const x0 = W * 0.04 + a.th + W * 0.04;
      const x1 = W * 0.96 - b.th - W * 0.04;
      const w0 = W;
      const h0 = H;
      let st: UnitSpec[] = [];
      W = x1 - x0;
      H = h0 * 0.8;
      try {
        st = compStack(mid.map((i) => words[i]));
      } finally {
        W = w0;
        H = h0;
      }
      for (const u of st) {
        u.ids = u.ids!.map((k) => mid[k]);
        u.x += x0;
        u.y += H * 0.1;
        u.from = { x: u.x, y: u.y, r: 0, s: 1 };
        u.mods = (u.mods || '').replace('acc', '').trim();
        us.push(u);
      }
    }
    return us;
  }

  function compDiamond(words: string[]): UnitSpec[] {
    const f = pick(['f-cond', 'f-black', 'f-impact']);
    const n = words.length;
    const sizes: number[] = [];
    let l = n;
    let k = 1;
    let up = true;
    while (l > 0) {
      sizes.push(Math.min(k, l));
      l -= k;
      if (up && k >= Math.ceil(Math.sqrt(n))) up = false;
      k += up ? 1 : -1;
      if (k < 1) k = 1;
    }
    const rows: number[][] = [];
    let i = 0;
    for (const z of sizes) {
      rows.push(words.slice(i, i + z).map((_, j) => i + j));
      i += z;
    }
    const R = rows.length;
    const mid = (R - 1) / 2;
    const us = rows.map((r, j) => {
      const m = measure(r.map((q) => words[q]).join(' '), f);
      const frac = R > 1 ? 1 - Math.abs(j - mid) / Math.max(1, mid) : 1;
      const tw = W * (0.3 + 0.55 * frac);
      const fs = Math.min((100 * tw) / m.w, (100 * H * 0.24) / m.h);
      return { ids: r, fs, h: (m.h * fs) / 100 };
    });
    let tot = us.reduce((a, u) => a + u.h, 0) * 1.04;
    const sc = Math.min(1, (H * 0.82) / Math.max(1, tot));
    tot *= sc;
    let y = (H - tot) / 2;
    return us.map((u, j) => {
      const hh = u.h * sc;
      const yy = y + hh / 2;
      y += hh * 1.04;
      return { ids: u.ids, font: f, fs: u.fs * sc, x: W / 2, y: yy, r: 0, mods: Math.abs(j - mid) < 0.6 ? 'acc' : j % 2 ? 'outline' : '', from: { x: W / 2, y: H / 2, r: 0, s: 0.2 } };
    });
  }

  function compRing(words: string[]): UnitSpec[] {
    const cf = pick(['f-black', 'f-impact', 'f-serif']);
    const rf = pick(['f-cond', 'f-mono']);
    const cm = measure(words[0], cf);
    const cfs = Math.min((100 * W * 0.4) / cm.w, (100 * H * 0.3) / cm.h);
    const us: UnitSpec[] = [{ ids: [0], font: cf, fs: cfs, x: W / 2, y: H / 2, r: 0, mods: 'acc', from: { x: W / 2, y: H / 2, r: 0, s: 0.3 } }];
    const rest = words.map((_, i) => i).slice(1);
    const rx = W * 0.38;
    const ry = H * 0.36;
    rest.forEach((id, j) => {
      const a = -Math.PI / 2 + (j * 2 * Math.PI) / rest.length;
      const m = measure(words[id], rf);
      const fs = Math.min((100 * W * 0.2) / m.w, H * 0.1);
      const x = W / 2 + rx * Math.cos(a);
      const y = H / 2 + ry * Math.sin(a);
      us.push({ ids: [id], font: rf, fs, x, y, r: 0, mods: j % 2 ? 'outline' : '', from: { x: W / 2, y: H / 2, r: 0, s: 0 } });
    });
    return us;
  }

  const COMPS: Record<string, (w: string[]) => UnitSpec[]> = {
    zigzag: compZigzag,
    cross: compCross,
    frame: compFrame,
    tower: compTower,
    chaos: compChaos,
    stack: compStack,
    hero: compHero,
    scatter: compScatter,
    diag: compDiag,
    center: compCenter,
    flow: compFlow,
    stair: compStair,
    column: compColumn,
    split: compSplit,
    grid: compGrid,
    arc: compArc,
    pyramid: compPyramid,
    initial: compInitial,
    caps: compCaps,
    climb: compClimb,
    wave: compWave,
    sandwich: compSandwich,
    billboard: compBillboard,
    spiral: compSpiral,
    corner: compCorner,
    echo: compEcho,
    mirror: compMirror,
    quote: compQuote,
    typewriter: compTypewriter,
    headline: compHeadline,
    pillars: compPillars,
    banners: compBanners,
    fan: compFan,
    ransom: compRansom,
    tilt: compTilt,
    bookends: compBookends,
    diamond: compDiamond,
    ring: compRing,
  };

  // --- Choreography & Sections ---
  const SCENES: Record<string, any> = {
    verse: {
      region: (n: number) => (n % 2 ? { x: 0.04, y: 0.06, w: 0.64, h: 0.88 } : { x: 0.32, y: 0.06, w: 0.64, h: 0.88 }),
      layouts: ['flow', 'stair', 'split', 'column', 'grid', 'caps', 'initial', 'climb', 'sandwich', 'typewriter', 'quote', 'corner', 'tilt'],
      themes: ['fade', 'rise', 'wipe', 'slam', 'skew', 'fly'],
      pan: 0.035,
      push: 0.03,
      chaos: 0.6,
    },
    pre: {
      region: () => ({ x: 0.14, y: 0.1, w: 0.72, h: 0.8 }),
      layouts: ['center', 'stack', 'zigzag', 'flow', 'arc', 'pyramid', 'climb', 'wave', 'echo', 'fan', 'diamond'],
      themes: ['zoom', 'stretch', 'pop', 'iris'],
      pan: 0,
      push: 0.09,
      chaos: 0.8,
      ramp: true,
    },
    chorus: {
      region: () => ({ x: 0, y: 0, w: 1, h: 1 }),
      layouts: ['hero', 'stack', 'diag', 'cross', 'frame', 'tower', 'flow', 'arc', 'pyramid', 'billboard', 'wave', 'headline', 'banners', 'ransom', 'bookends'],
      themes: ['collide', 'slam', 'gravity', 'zoom', 'flip', 'split'],
      pan: 0,
      push: 0.05,
      chaos: 1.2,
    },
    bridge: {
      region: () => ({ x: 0.27, y: 0.2, w: 0.46, h: 0.6 }),
      layouts: ['center', 'hero', 'flow', 'column', 'arc', 'initial', 'billboard', 'mirror', 'quote', 'ring', 'spiral'],
      themes: ['fade', 'iris', 'wave', 'cascade', 'orbit'],
      pan: 0.015,
      push: 0.06,
      chaos: 0.2,
    },
  };
  const sceneOf = () => (S.choreo && S.sec ? SCENES[S.sec.type] : null);

  function regionRect() {
    const sc = S.sec && SCENES[S.sec.type];
    const base = S.scene;
    if (!S.choreo || !sc || !base) return base;
    const r = sc.region(S.sec.num || 1);
    const out = { x: base.x + base.w * r.x, y: base.y + base.h * r.y, w: base.w * r.w, h: base.h * r.h };
    if (out.w < base.w * 0.25 || out.h < base.h * 0.25) return base;
    return out;
  }

  function layoutFor(words: string[], ctx: any): string {
    const n = words.length;
    if (ctx.adlibOnly) return 'center';
    const fits = (L: string) =>
      ({
        stair: n <= 7,
        column: n <= 7,
        grid: n <= 9,
        zigzag: n >= 2 && n <= 6,
        cross: n >= 3 && n <= 10,
        frame: n >= 4 && n <= 10,
        tower: n >= 3 && n <= 9,
        chaos: n >= 2 && n <= 9,
        arc: n >= 3 && n <= 8,
        pyramid: n >= 3 && n <= 10,
        caps: n >= 3 && n <= 7,
        climb: n >= 3 && n <= 7,
        wave: n >= 3 && n <= 7,
        sandwich: n >= 3 && n <= 12,
        billboard: n >= 2 && n <= 9,
        spiral: n >= 3 && n <= 5,
        corner: n >= 2 && n <= 10,
        echo: n >= 2 && n <= 7,
        mirror: n >= 2 && n <= 8,
        quote: n >= 3 && n <= 14,
        typewriter: n >= 2 && n <= 16,
        headline: n >= 2 && n <= 10,
        pillars: n >= 3 && n <= 10,
        banners: n >= 3 && n <= 7,
        fan: n >= 3 && n <= 5,
        ransom: n >= 3 && n <= 10,
        tilt: n >= 3 && n <= 10,
        bookends: n >= 3 && n <= 9,
        diamond: n >= 4 && n <= 12,
        ring: n >= 4 && n <= 7,
        initial: n >= 2 && n <= 12 && /^[\p{L}\p{N}]/u.test(words[0] || '') && !RTL.test(words.join(' ')),
      }[L] ?? true);

    const scn = sceneOf();
    if (scn && !(ctx.dur && ctx.dur < 1.5) && n > 2) {
      const pool = scn.layouts.filter(fits);
      if (pool.length) {
        const h0 = hashStr((ctx.text || words.join(' ')).toLowerCase());
        const j = ctx.chorus ? h0 + (ctx.rep || 0) * 3 : (S.sec.i || 0) + (S.sec.num || 1) * 2 + (ctx.rep || 0);
        let L = pool[j % pool.length];
        if (L === S.prevLay && pool.length > 1) L = pool[(j + 1) % pool.length];
        return L;
      }
    }
    const h = hashStr(words.join(' ').toLowerCase());
    let chaosEff = S.chaos;
    if (scn) chaosEff = Math.min(1, chaosEff * scn.chaos);
    if (chaosEff > 0 && n >= 3 && !(ctx.dur && ctx.dur < 1.5) && h % 100 < chaosEff * 100) {
      const pool = ['zigzag', 'cross', 'frame', 'tower', 'chaos'].filter(fits);
      if (pool.length) {
        let L = pool[((h >>> 8) + (ctx.rep || 0)) % pool.length];
        if (L === S.prevLay && pool.length > 1) L = pool[((h >>> 8) + (ctx.rep || 0) + 1) % pool.length];
        return L;
      }
    }
    if (n <= 2) return 'hero';
    if (ctx.dur && ctx.dur < 1.5) return n <= 6 ? 'center' : 'flow';
    if (ctx.first) return n <= 6 ? 'hero' : 'diag';
    if (ctx.last) return n <= 9 ? 'stack' : 'flow';
    const pool = (
      n <= 4
        ? ['stair', 'column', 'grid', 'split', 'arc', 'initial', 'climb', 'billboard', 'headline', 'echo', 'mirror', 'corner', 'pillars', 'banners', 'fan', 'ring']
        : n <= 7
          ? ['flow', 'stair', 'split', 'column', 'grid', 'arc', 'pyramid', 'caps', 'initial', 'climb', 'wave', 'sandwich', 'billboard', 'spiral', 'corner', 'echo', 'mirror', 'quote', 'typewriter', 'headline', 'pillars', 'banners', 'fan', 'ransom', 'tilt', 'bookends', 'diamond', 'ring']
          : n <= 12
            ? ['flow', 'split', 'stack', 'pyramid', 'initial', 'sandwich', 'quote', 'typewriter', 'ransom', 'tilt', 'diamond', 'corner', 'pillars']
            : ['flow', 'stack', 'typewriter', 'quote']
    ).filter(fits);
    let L = pool[(ctx.k + (ctx.rep || 0)) % pool.length];
    if (L === S.prevLay && pool.length > 1) L = pool[(ctx.k + (ctx.rep || 0) + 1) % pool.length];
    return L;
  }

  function composeOne(words: string[]): UnitSpec[] {
    const ctx = S.lineCtx || {};
    S.lastComp = layoutFor(words, ctx);
    S.prevLay = S.lastComp;
    RNG = seeded(hashStr(words.join(' ').toLowerCase() + '|' + S.lastComp + '|' + ((S.lineCtx && S.lineCtx.rep) || 0)));
    try {
      const us = COMPS[S.lastComp](words);
      if (ctx.chorus) {
        let big: UnitSpec | null = null;
        for (const u of us) if (!u.deco && (!big || u.fs > big.fs)) big = u;
        if (big) big.mods = (big.mods || '').replace('outline', '').trim() + ' acc';
      }
      if (ctx.adlibOnly) {
        for (const u of us) {
          u.fs *= 0.6;
          u.mods = '';
          u.font = 'f-serif';
        }
      }
      return us;
    } finally {
      RNG = null;
    }
  }

  function inScreen<T>(scr: { x: number; y: number; w: number; h: number }, fn: () => T): T {
    const w = W;
    const h = H;
    W = scr.w;
    H = scr.h;
    try {
      return fn();
    } finally {
      W = w;
      H = h;
    }
  }

  function boxOf(u: UnitSpec, words: string[]) {
    const txt = u.deco ? u.text! : u.ids!.map((i) => words[i]).join(' ');
    const m = measure(txt, u.font);
    const k = u.fs / 100;
    const w = m.w * k;
    const h = m.h * k;
    const a = Math.abs(((u.r || 0) * Math.PI) / 180);
    const c = Math.cos(a);
    const sn = Math.sin(a);
    const bw = w * c + h * sn;
    const bh = w * sn + h * c;
    return { x0: u.x - bw / 2, x1: u.x + bw / 2, y0: u.y - bh / 2, y1: u.y + bh / 2, w, h };
  }

  function fit(units: UnitSpec[], words: string[]) {
    const m = Math.min(W, H) * 0.02;
    for (const u of units) {
      if (u.deco) continue;
      for (let k = 0; k < 8; k++) {
        const b = boxOf(u, words);
        const bw = b.x1 - b.x0;
        const bh = b.y1 - b.y0;
        if (bw > W - 2 * m || bh > H - 2 * m) {
          u.fs *= 0.9;
          continue;
        }
        if (b.x0 < m) u.x += m - b.x0;
        if (b.x1 > W - m) u.x -= b.x1 - (W - m);
        if (b.y0 < m) u.y += m - b.y0;
        if (b.y1 > H - m) u.y -= b.y1 - (H - m);
        break;
      }
    }
    return units;
  }

  function declutter(units: UnitSpec[], words: string[]) {
    const real = units.filter((u) => !u.deco);
    if (real.length < 2 && !real.some((u) => boxOf(u, words).x1 > W)) return fit(units, words);
    const pad = Math.min(W, H) * 0.012;
    real.forEach((u) => (u.fs0 = u.fs0 || u.fs));
    for (let it = 0; it < 80; it++) {
      let hit = false;
      const B = real.map((u) => boxOf(u, words));
      for (let i = 0; i < real.length; i++) {
        for (let j = i + 1; j < real.length; j++) {
          const a = B[i];
          const b = B[j];
          if (a.x0 < b.x1 + pad && b.x0 < a.x1 + pad && a.y0 < b.y1 + pad && b.y0 < a.y1 + pad) {
            hit = true;
            const big = a.w * a.h > b.w * b.h ? i : j;
            const sm = big === i ? j : i;
            if (real[big].fs > real[big].fs0! * 0.5) real[big].fs *= 0.92;
            if (real[sm].fs > real[sm].fs0! * 0.6) real[sm].fs *= 0.97;
            const ox = Math.min(a.x1, b.x1) - Math.max(a.x0, b.x0);
            const oy = Math.min(a.y1, b.y1) - Math.max(a.y0, b.y0);
            const ui = real[i];
            const uj = real[j];
            if (ox < oy) {
              const d = (ui.x < uj.x ? -1 : 1) * (ox + pad) * 0.3;
              ui.x += d;
              uj.x -= d;
            } else {
              const d = (ui.y < uj.y ? -1 : 1) * (oy + pad) * 0.3;
              ui.y += d;
              uj.y -= d;
            }
          }
        }
      }
      if (!hit) break;
    }
    return fit(units, words);
  }

  // --- Camera modes (Auto / Follow / Stream) ---
  const camOn = () => S.camMode && S.camMode !== 'off' && !S.low;
  function camEff() {
    if (S.camMode !== 'auto') return S.camMode;
    const L = S.lines && S.lines[S.idx];
    if (L && L.sec) return L.sec.type === 'verse' && hashStr((S.title || '') + '|v' + L.sec.num + '|stream') % 100 < 40 ? 'stream' : 'follow';
    const h = hashStr((S.title || '') + '|' + (S.artist || '') + '|cam') % 100;
    return h < (S.fontBias === 'intense' ? 85 : 70) ? 'follow' : 'stream';
  }
  const journey = () => camEff() === 'follow' && camOn();
  const streamOn = () => camEff() === 'stream' && camOn();

  function camPick(words: string[]) {
    const ctx = S.lineCtx || {};
    const sec = S.sec && S.sec.type;
    const base = (sec && ({ verse: 0.25, pre: 0.4, chorus: 0.6, bridge: 0.3 } as any)[sec]) ?? 0.35;
    const amt = (S.camAmt ?? 50) / 50;
    const want = Math.min(1, base * amt);
    const h = (hashStr(words.join(' ').toLowerCase() + '|cam|' + (ctx.rep || 0)) % 1000) / 1000;
    const prev = S.lastCamLine === S.idx - 1 && sec !== 'chorus';
    const ok = !prev && h < want;
    if (ok) S.lastCamLine = S.idx;
    return ok;
  }

  function compose(words: string[]) {
    const R0 = streamOn() && S.idx >= 0 ? S.scene : S.region || S.scene;
    return [
      {
        scr: R0,
        units: inScreen(R0, () => {
          const us = streamOn() && S.idx >= 0 ? compStream(words) : declutter(composeOne(words), words);
          if (RTL.test(words.join(' '))) {
            for (const u of us) {
              u.x = W - u.x;
              if (u.from) u.from.x = W - u.from.x;
              if (u.r) u.r = -u.r;
            }
          }
          S.followZ = 0;
          if (camEff() === 'follow' && camOn() && words.length >= 4 && !(S.lineCtx?.dur && S.lineCtx.dur < 2) && camPick(words)) {
            let Z = 1.6;
            for (const u of us) {
              if (u.deco) continue;
              const b = boxOf(u, words);
              Z = Math.min(Z, (0.8 * W) / Math.max(1, b.x1 - b.x0), (0.62 * H) / Math.max(1, b.y1 - b.y0));
            }
            if (Z >= 1.3) {
              const cx = W / 2;
              const cy = H / 2;
              for (const u of us) {
                u.x = cx + (u.x - cx) * Z;
                u.y = cy + (u.y - cy) * Z;
                u.fs *= Z;
                if (u.from) {
                  u.from.x = cx + (u.from.x - cx) * Z;
                  u.from.y = cy + (u.from.y - cy) * Z;
                }
              }
              S.followZ = Z;
              const L = S.lastComp || '';
              const path = ['arc', 'spiral', 'wave', 'climb', 'banners', 'fan', 'zigzag', 'chaos', 'diag'];
              const stacked = ['stack', 'caps', 'pyramid', 'diamond', 'typewriter', 'quote', 'sandwich', 'stair', 'column', 'tilt', 'tower', 'headline', 'split', 'grid'];
              const rows = new Set(us.filter((u) => !u.deco).map((u) => Math.round(u.y / (H * 0.08)))).size;
              const h = hashStr(words.join(' ') + '|shot');
              S.camShot = path.includes(L)
                ? h % 4 === 0
                  ? 'open'
                  : 'follow'
                : stacked.includes(L) && rows >= 2
                  ? h % 3 === 0
                    ? 'open'
                    : 'crane'
                  : rows <= 1
                    ? h % 2
                      ? 'dolly'
                      : 'open'
                    : ['follow', 'open', 'dolly'][h % 3];
            }
          }
          if (camEff() === 'stream' && camOn() && S.lastComp !== 'stream') {
            let y0 = 1e9;
            let y1 = -1e9;
            for (const u of us) {
              if (u.deco) continue;
              const b = boxOf(u, words);
              y0 = Math.min(y0, b.y0);
              y1 = Math.max(y1, b.y1);
            }
            const f = y1 > y0 ? Math.max(0.55, Math.min(1, (0.4 * H) / (y1 - y0))) : 1;
            if (f < 1) {
              const cx = W / 2;
              const cy = (y0 + y1) / 2;
              for (const u of us) {
                u.x = cx + (u.x - cx) * f;
                u.y = cy + (u.y - cy) * f;
                u.fs *= f;
                if (u.from) {
                  u.from.x = cx + (u.from.x - cx) * f;
                  u.from.y = cy + (u.from.y - cy) * f;
                }
              }
            }
          }
          return us;
        }),
      },
    ];
  }

  function wordTimes(words: string[], t0: number, t1: number): number[] {
    const span = Math.min((t1 - t0) * 0.72, words.length * 0.42);
    const wt = words.map((w) => w.length + 2);
    const tot = wt.reduce((a, b) => a + b, 0);
    let acc = 0;
    return wt.map((x) => {
      const t = t0 + (span * acc) / Math.max(1, tot);
      acc += x;
      return t;
    });
  }

  function fallOut(e: HTMLElement, stagger = 55) {
    let k = 0;
    let end = 0;
    const vh = innerHeight;
    for (const el of e.querySelectorAll('.u')) {
      const hEl = el as HTMLElement;
      if (hEl.style.visibility === 'hidden') continue;
      const r = hEl.getBoundingClientRect();
      if (!r.height) continue;
      const f = S.exitFast || 1;
      const dist = vh - r.top + r.height * 0.15 + 60;
      const dur = Math.round((650 + 520 * Math.min(1.6, dist / vh)) * f);
      const delay = Math.round(k++ * stagger * f);
      hEl.animate(
        [
          { translate: '0 0', rotate: '0deg', opacity: 1 },
          { opacity: 1, offset: 0.35 },
          { translate: `${rnd(-r.width * 0.15, r.width * 0.15)}px ${dist}px`, rotate: `${rnd(-28, 28)}deg`, opacity: 0 },
        ],
        { duration: dur, delay, easing: 'cubic-bezier(.5,0,.85,.4)', fill: 'forwards' },
      );
      end = Math.max(end, delay + dur);
    }
    return end;
  }

  const aboveTop = (i = 0) => -(S.scene ? S.scene.y : 0) - H * 0.45 - i * H * 0.08;
  const THEMES: Record<string, any> = {
    slam: {
      in: (u: UnitSpec, i: number) => ({ x: u.x + (i % 2 ? 1 : -1) * W * 0.7, y: u.y, r: u.r || 0, s: 1 }),
      out: (e: HTMLElement, sc: any) => {
        e.style.transform = `translateX(${pick([-1, 1]) * sc.w * 0.6}px) skewX(${rnd(-20, 20)}deg)`;
        e.style.opacity = '0';
      },
    },
    drop: {
      in: (u: UnitSpec) => ({ x: u.x, y: aboveTop(), r: (u.r || 0) + rnd(-8, 8), s: 1 }),
      out: (e: HTMLElement) => fallOut(e, 30),
    },
    zoom: {
      in: (u: UnitSpec) => ({ x: u.x, y: u.y, r: u.r || 0, s: 3.2 }),
      out: (e: HTMLElement) => {
        e.style.transform = 'scale(2.2)';
        e.style.opacity = '0';
      },
    },
    spin: {
      in: (u: UnitSpec) => ({ x: u.x, y: u.y, r: (u.r || 0) + pick([-1, 1]) * 160, s: 0.15 }),
      out: (e: HTMLElement) => {
        e.style.transform = `rotate(${pick([-1, 1]) * 30}deg) scale(.2)`;
        e.style.opacity = '0';
      },
    },
    fade: {
      in: (u: UnitSpec) => ({ x: u.x, y: u.y + H * 0.03, r: u.r || 0, s: 1.04 }),
      out: (e: HTMLElement) => {
        e.style.transform = `translateY(${-H * 0.03}px)`;
        e.style.opacity = '0';
      },
    },
    wipe: {
      in: (u: UnitSpec) => ({ x: u.x, y: u.y, r: u.r || 0, s: 1 }),
      out: (e: HTMLElement, sc: any) => {
        e.style.transform = `translateX(${sc.w * 0.15}px)`;
        e.style.opacity = '0';
      },
    },
    rise: {
      in: (u: UnitSpec) => ({ x: u.x, y: u.y + H * 0.06, r: u.r || 0, s: 1 }),
      out: (e: HTMLElement, sc: any) => {
        e.style.transform = `translateY(${-sc.h * 0.3}px)`;
        e.style.opacity = '0';
      },
    },
    glitch: {
      in: (u: UnitSpec) => ({ x: u.x, y: u.y, r: u.r || 0, s: 1 }),
      out: (e: HTMLElement) => {
        e.classList.add('ex-glitch');
      },
    },
    pop: {
      in: (u: UnitSpec) => ({ x: u.x, y: u.y, r: u.r || 0, s: 0.3 }),
      out: (e: HTMLElement) => {
        e.style.transform = 'scale(.6)';
        e.style.opacity = '0';
      },
    },
    collide: {
      in: (u: UnitSpec) => ({ x: u.x, y: u.y, r: u.r || 0, s: 1 }),
      out: (e: HTMLElement, sc: any) => {
        const cx = sc.w / 2;
        const cy = sc.h / 2;
        for (const el of e.querySelectorAll('.u')) {
          const hEl = el as HTMLElement;
          if (hEl.style.visibility === 'hidden') continue;
          const m = /translate\(([-\d.]+)px, ?([-\d.]+)px\)/.exec(hEl.style.transform) || [0, cx, cy];
          const dx = +m[1] - cx;
          const dy = +m[2] - cy;
          const d = Math.hypot(dx, dy) || 1;
          hEl.animate(
            [
              { translate: '0 0', scale: 1, opacity: 1 },
              { translate: `${(dx / d) * sc.w * 0.35}px ${(dy / d) * sc.h * 0.35}px`, scale: 1.6, opacity: 0 },
            ],
            { duration: Math.round(520 * (S.exitFast || 1)), easing: 'cubic-bezier(.1,.7,.3,1)', fill: 'forwards' },
          );
        }
      },
    },
    gravity: {
      in: (u: UnitSpec, i: number) => ({ x: u.x + rnd(-W * 0.03, W * 0.03), y: aboveTop(i), r: (u.r || 0) + rnd(-14, 14), s: 1 }),
      out: (e: HTMLElement) => fallOut(e, 55),
    },
    flip: {
      in: (u: UnitSpec) => ({ x: u.x, y: u.y, r: u.r || 0, s: 1, ex: 'rotateX(-100deg)', id: 'rotateX(0deg)' }),
      out: (e: HTMLElement) => {
        e.style.transform = 'perspective(1600px) rotateX(85deg)';
        e.style.opacity = '0';
      },
    },
    swing: {
      in: (u: UnitSpec, i: number) => ({ x: u.x, y: u.y, r: u.r || 0, s: 1, ex: `rotateY(${i % 2 ? 95 : -95}deg)`, id: 'rotateY(0deg)' }),
      out: (e: HTMLElement) => {
        e.style.transform = 'perspective(1600px) rotateY(-80deg)';
        e.style.opacity = '0';
      },
    },
    stretch: {
      in: (u: UnitSpec, i: number) => ({ x: u.x + (i % 2 ? 1 : -1) * W * 0.25, y: u.y, r: u.r || 0, s: 1, ex: 'scale(3.2,.35)', id: 'scale(1,1)' }),
      out: (e: HTMLElement, sc: any) => {
        e.style.transform = `translateX(${sc.w * 0.2}px) scale(3,.3)`;
        e.style.opacity = '0';
      },
    },
    squash: {
      in: (u: UnitSpec) => ({ x: u.x, y: u.y, r: u.r || 0, s: 1, ex: 'scale(1.4,0)', id: 'scale(1,1)' }),
      out: (e: HTMLElement) => {
        e.style.transform = 'scale(1.3,0)';
        e.style.opacity = '0';
      },
    },
    rubber: {
      in: (u: UnitSpec) => ({ x: u.x, y: u.y, r: u.r || 0, s: 1, ex: 'scale(.2,1.9)', id: 'scale(1,1)' }),
      out: (e: HTMLElement) => {
        e.style.transform = 'scale(.1,1.6)';
        e.style.opacity = '0';
      },
    },
    skew: {
      in: (u: UnitSpec) => ({ x: u.x, y: u.y + H * 0.25, r: u.r || 0, s: 1, ex: 'skewX(-38deg)', id: 'skewX(0deg)' }),
      out: (e: HTMLElement, sc: any) => {
        e.style.transform = `translateY(${-sc.h * 0.2}px) skewX(35deg)`;
        e.style.opacity = '0';
      },
    },
    fly: {
      in: (u: UnitSpec) => {
        const a = Math.random() * Math.PI * 2;
        const d = Math.max(W, H) * 0.8;
        return { x: u.x + Math.cos(a) * d, y: u.y + Math.sin(a) * d, r: (u.r || 0) + rnd(-120, 120), s: 0.6 };
      },
      out: (e: HTMLElement, sc: any) => {
        const a = Math.random() * Math.PI * 2;
        e.style.transform = `translate(${Math.cos(a) * sc.w * 0.6}px,${Math.sin(a) * sc.h * 0.6}px) rotate(${rnd(-60, 60)}deg)`;
        e.style.opacity = '0';
      },
    },
    orbit: {
      in: (u: UnitSpec) => {
        const cx = W / 2;
        const cy = H / 2;
        const dx = u.x - cx;
        const dy = u.y - cy;
        const a = pick([-1, 1]) * 1.4;
        const c = Math.cos(a);
        const sn = Math.sin(a);
        return { x: cx + dx * c - dy * sn, y: cy + dx * sn + dy * c, r: (u.r || 0) + a * 57, s: 0.5 };
      },
      out: (e: HTMLElement) => {
        e.style.transform = `rotate(${pick([-1, 1]) * 45}deg) scale(.4)`;
        e.style.opacity = '0';
      },
    },
    split: {
      in: (u: UnitSpec) => ({ x: u.x, y: u.y, r: u.r || 0, s: 1 }),
      out: (e: HTMLElement) => {
        e.style.transform = 'scale(1,.02)';
        e.style.opacity = '0';
      },
    },
    iris: {
      in: (u: UnitSpec) => ({ x: u.x, y: u.y, r: u.r || 0, s: 1.08 }),
      out: (e: HTMLElement) => {
        e.style.transform = 'scale(.85)';
        e.style.opacity = '0';
      },
    },
    cascade: {
      letters: true,
      in: (u: UnitSpec) => ({ x: u.x, y: u.y, r: u.r || 0, s: 1 }),
      out: (e: HTMLElement, sc: any) => {
        e.style.transform = `translateY(${sc.h * 0.25}px)`;
        e.style.opacity = '0';
      },
    },
    wave: {
      letters: true,
      in: (u: UnitSpec) => ({ x: u.x, y: u.y, r: u.r || 0, s: 1 }),
      out: (e: HTMLElement, sc: any) => {
        e.style.transform = `translateY(${-sc.h * 0.2}px)`;
        e.style.opacity = '0';
      },
    },
  };

  const THEME_SETS: Record<string, string[]> = {
    mixed: Object.keys(THEMES).filter((t) => t !== 'glitch'),
    energetic: ['collide', 'gravity', 'slam', 'drop', 'pop', 'spin', 'zoom', 'stretch', 'squash', 'rubber', 'fly', 'flip', 'skew'],
    smooth: ['fade', 'wipe', 'rise', 'zoom', 'iris', 'split', 'swing', 'cascade', 'wave', 'orbit'],
  };

  function pickTheme() {
    if (S.low) return pick(['fade', 'rise', 'wipe']);
    if (S.lineCtx?.chorus && S.lineCtx.text) {
      const scn0 = sceneOf();
      const set = (scn0 ? scn0.themes : THEME_SETS.mixed).filter((t: string) => t !== 'glitch');
      const j = hashStr(S.lineCtx.text.toLowerCase()) + (S.lineCtx.rep || 0) * 5;
      let t = set[j % set.length];
      if (t === S.lastTheme && set.length > 1) t = set[(j + 1) % set.length];
      return (S.lastTheme = t);
    }
    let set = THEME_SETS.mixed;
    const scn = sceneOf();
    if (scn) set = scn.themes;
    const o = set.filter((t) => t !== S.lastTheme);
    return (S.lastTheme = pick(o.length ? o : set));
  }

  // --- Stream & Canvas managers ---
  const ST: any = { live: [], lastIdx: -9, path: null, cam: null, pending: null };
  function streamClear() {
    const L = ST.live;
    ST.live = [];
    ST.path = null;
    ST.cam = null;
    for (const o of L) {
      o.noCanvas = true;
      retire(o);
    }
  }
  function streamKeep(c: any) {
    const i = S.idx;
    const L = S.lines[i];
    if (c.isTitle || !c.end || !L || !L.text || ST.lastIdx !== i - 1 || !c.path) {
      streamClear();
      ST.lastIdx = i;
      return false;
    }
    ST.lastIdx = i;
    ST.live.push(c);
    return true;
  }
  const PATH_AIM: Record<string, [number, number]> = {
    right: [0.4, 0.52],
    down: [0.42, 0.4],
    diag: [0.42, 0.42],
    vert: [0.5, 0.38],
    wave: [0.42, 0.5],
    crescendo: [0.42, 0.56],
    rise: [0.42, 0.58],
    slam: [0.5, 0.5],
    arc: [0.5, 0.5],
  };
  function pathCamTo(x: number, y: number, dur: number, ease?: string | null) {
    ST.cam = { x, y };
    const all = ST.live.concat(S.cur ? [S.cur] : [], ST.pending ? [ST.pending] : []);
    for (const c of all) {
      for (const q of c.P) {
        if (q.pa) {
          try {
            q.pa.commitStyles();
          } catch {}
          q.pa.cancel();
        }
        const o = c.o || { x: 0, y: 0 };
        const from = getComputedStyle(q.exit).translate;
        const to = `${(o.x - x).toFixed(1)}px ${(o.y - y).toFixed(1)}px`;
        q.exit.style.translate = to;
        q.pa = dur
          ? q.exit.animate([{ translate: from === 'none' ? '0px 0px' : from }, { translate: to }], {
              duration: dur,
              easing: ease || 'cubic-bezier(.33,0,.2,1)',
            })
          : null;
      }
    }
    const q0 = all[0]?.P[0];
    if (q0) {
      const W0 = q0.scr.w;
      const H0 = q0.scr.h;
      for (const c of all) {
        for (const u of c.U) {
          if (!u.geo) continue;
          const o = c.o || { x: 0, y: 0 };
          const r = u.geo.fs * 2.5;
          const sx = u.geo.x + o.x - x;
          const sy = u.geo.y + o.y - y;
          const far = sx + r < -W0 * 0.5 || sx - r > W0 * 1.5 || sy + r < -H0 * 0.5 || sy - r > H0 * 1.5;
          const d = far ? 'none' : '';
          if (u.el.style.display !== d) u.el.style.display = d;
        }
      }
    }
    const W0 = S.cur?.P[0]?.scr.w ?? W;
    const H0 = S.cur?.P[0]?.scr.h ?? H;
    ST.live = ST.live.filter((o: any, k: number) => {
      const b = o.bbox;
      const far = !b || b.x1 < x - W0 * 0.6 || b.x0 > x + W0 * 1.6 || b.y1 < y - H0 * 0.6 || b.y0 > y + H0 * 1.6;
      if (far || ST.live.length - k > 6) {
        o.g.style.transition = 'opacity .8s ease';
        o.g.style.opacity = '0';
        setTimeout(() => o.g.remove(), 850);
        return false;
      }
      return true;
    });
  }
  function pathAim(c: any, u: any): [number, number] {
    const q = c.P[0];
    const w0 = q.scr.w;
    const h0 = q.scr.h;
    const o = c.o || { x: 0, y: 0 };
    if (c.wheel) return [c.wheel.cx + o.x - w0 * 0.5, c.wheel.cy + o.y - h0 * 0.55];
    const a = PATH_AIM[c.phase] || [0.45, 0.45];
    return [u.geo.x + o.x - w0 * a[0], u.geo.y + o.y - h0 * a[1]];
  }
  function pathArrange(C: any) {
    const pl = S.pathLine;
    S.pathLine = null;
    C.path = true;
    C.phase = pl.phase;
    C.wheel = pl.wheel;
    C.o = { x: pl.ox, y: pl.oy };
    ST.lastIdx = S.idx;
    let x0 = 1e9;
    let y0 = 1e9;
    let x1 = -1e9;
    let y1 = -1e9;
    for (const u of C.U) {
      if (!u.geo) continue;
      const r = u.geo.fs * 3;
      x0 = Math.min(x0, u.geo.x - r);
      x1 = Math.max(x1, u.geo.x + r);
      y0 = Math.min(y0, u.geo.y - r);
      y1 = Math.max(y1, u.geo.y + r);
    }
    C.bbox = { x0: x0 + C.o.x, y0: y0 + C.o.y, x1: x1 + C.o.x, y1: y1 + C.o.y };
    if (C.wheel) {
      for (const q of C.P) {
        q.cam.style.transformOrigin = `${C.wheel.cx.toFixed(1)}px ${C.wheel.cy.toFixed(1)}px`;
        q.cam.style.animation = 'none';
      }
    }
    const first = C.U.filter((u: any) => u.geo && !u.deco).sort((a: any, b: any) => a.t - b.t)[0];
    if (!first) return;
    const [tx, ty] = pathAim(C, first);
    const fresh = !ST.cam || !ST.live.length;
    if (fresh) {
      ST.pending = C;
      pathCamTo(tx, ty, 0);
      ST.pending = null;
      return;
    }
    for (const q of C.P) q.exit.style.translate = `${(C.o.x - ST.cam.x).toFixed(1)}px ${(C.o.y - ST.cam.y).toFixed(1)}px`;
    ST.pending = C;
    pathCamTo(tx, ty, 650);
    ST.pending = null;
    const n = ST.live.length;
    ST.live.forEach((o: any, k: number) => {
      const age = n - k;
      o.g.style.transition = 'opacity .7s';
      o.g.style.opacity = String(age === 1 ? 0.6 : age === 2 ? 0.38 : 0.22);
    });
  }
  function pathWord(c: any, s: any) {
    if (c !== S.cur || !s || !s.el) return;
    const u = c.U.find((q: any) => q.el === s.el || q.el.contains(s.el));
    if (!u || !u.geo) return;
    const gap = s.next != null ? s.next - s.t : 0.8;
    const dur = c.phase === 'slam' ? 190 : Math.round(Math.max(280, Math.min(620, gap * 800)));
    if (c.wheel && u.theta != null) {
      for (const q of c.P) {
        if (q.wa) {
          try {
            q.wa.commitStyles();
          } catch {}
          q.wa.cancel();
        }
        const from = getComputedStyle(q.cam).rotate;
        const to = `${(-(u.theta + 90)).toFixed(2)}deg`;
        q.cam.style.rotate = to;
        q.wa = q.cam.animate([{ rotate: from === 'none' ? '0deg' : from }, { rotate: to }], {
          duration: dur,
          easing: 'cubic-bezier(.33,0,.2,1)',
        });
      }
      return;
    }
    const [tx, ty] = pathAim(c, u);
    pathCamTo(tx, ty, dur, c.phase === 'slam' ? 'cubic-bezier(.12,.9,.2,1)' : null);
  }

  const EASE = 'cubic-bezier(.65,0,.35,1)';
  const camCur = (cam: HTMLElement, prop: 'translate' | 'scale') => {
    const v = getComputedStyle(cam)[prop];
    return v && v !== 'none' ? v : prop === 'scale' ? '1' : '0px 0px';
  };
  function camAnim(c: any, cam: HTMLElement, kf: Keyframe[], opt: KeyframeAnimationOptions) {
    if (c.fa) {
      try {
        c.fa.commitStyles();
      } catch {}
      c.fa.cancel();
    }
    const a: any = cam.animate(kf, Object.assign({ fill: 'forwards' }, opt));
    c.fa = a;
    a.onfinish = () => {
      try {
        a.commitStyles();
      } catch {}
      a.cancel();
      if (c.fa === a) {
        c.fa = null;
        if (a.next) a.next();
      }
    };
    return a;
  }
  function camFollowTo(c: any, x: number, y: number, instant: boolean, hold: number, gap: number) {
    for (const q of c.P) {
      const cam = q.cam;
      const tx = q.scr.w / 2 - x;
      const ty = q.scr.h / 2 - y;
      const tgt = `${tx.toFixed(1)}px ${ty.toFixed(1)}px`;
      if (instant) {
        cam.style.translate = tgt;
        cam.style.scale = '1';
        continue;
      }
      const dur = Math.round(Math.max(280, Math.min(620, (gap || 0.6) * 1000 * 0.85)));
      const a = camAnim(c, cam, [{ translate: camCur(cam, 'translate'), scale: camCur(cam, 'scale') }, { translate: tgt, scale: '1' }], {
        duration: dur,
        easing: EASE,
      });
      if (hold > 1.1) {
        const ang = (hashStr(tgt) % 628) / 100;
        const d = Math.min(q.scr.w, q.scr.h) * 0.035;
        a.next = () =>
          camAnim(c, cam, [{ translate: tgt }, { translate: `${(tx + Math.cos(ang) * d).toFixed(1)}px ${(ty + Math.sin(ang) * d).toFixed(1)}px` }], {
            duration: Math.round((hold - dur / 1000) * 1000),
            easing: 'cubic-bezier(.3,0,.4,1)',
          });
      }
    }
  }
  function camFollowStart(c: any) {
    if (!c || !c.follow) return;
    let first: any = null;
    for (const u of c.U) if (u.geo && !u.el.classList.contains('ghost') && (!first || u.t < first.t)) first = u;
    if (!first) return;
    const tr = S.camTravel;
    S.camTravel = null;
    for (const q of c.P) {
      const cam = q.cam;
      const tx = q.scr.w / 2 - first.geo.x;
      const ty = q.scr.h / 2 - first.geo.y;
      if (tr) {
        cam.style.translate = `${(tx + tr.x * q.scr.w).toFixed(1)}px ${(ty + tr.y * q.scr.h).toFixed(1)}px`;
        camAnim(c, cam, [{ translate: cam.style.translate }, { translate: `${tx.toFixed(1)}px ${ty.toFixed(1)}px` }], { duration: 650, easing: EASE });
      } else {
        cam.style.translate = `${tx.toFixed(1)}px ${ty.toFixed(1)}px`;
      }
    }
    if (c.shot === 'crane') for (const q of c.P) q.cam.style.translate = `0px ${(q.scr.h / 2 - first.geo.y).toFixed(1)}px`;
    if (c.shot === 'dolly') {
      let last = first;
      for (const u of c.U) if (u.geo && !u.el.classList.contains('ghost') && u.t >= last.t) last = u;
      const dur = Math.max(1200, ((c.end || 0) - (c.start || 0)) * 1000 * 0.82);
      for (const q of c.P) {
        const cam = q.cam;
        const from = `${(q.scr.w / 2 - first.geo.x).toFixed(1)}px ${(q.scr.h / 2 - first.geo.y).toFixed(1)}px`;
        const to = `${(q.scr.w / 2 - last.geo.x).toFixed(1)}px ${(q.scr.h / 2 - last.geo.y).toFixed(1)}px`;
        cam.style.translate = from;
        const go = () => camAnim(c, cam, [{ translate: from }, { translate: to }], { duration: dur, easing: 'cubic-bezier(.45,0,.55,1)' });
        tr ? setTimeout(go, 720) : go();
      }
    }
  }
  function camFollowWord(c: any, s: any) {
    if (!c || !c.follow || !s || !s.el) return;
    const u = c.U.find((q: any) => q.el === s.el || q.el.contains(s.el));
    if (!u || !u.geo) return;
    const ur = u.el.getBoundingClientRect();
    const sr = s.el.getBoundingClientRect();
    const dx = sr.left + sr.width / 2 - (ur.left + ur.width / 2);
    const dy = sr.top + sr.height / 2 - (ur.top + ur.height / 2);
    const gap = s.next != null ? s.next - s.t : 1.2;
    const last = !c.spans.some((o: any) => o.t > s.t);
    if (c.shot === 'dolly') {
      if (last) c.revealAt = Math.max(s.t + 0.55, (c.end || s.t + 2) - 1.0);
      return;
    }
    if (c.shot === 'open') {
      if (!c.opened) {
        c.opened = true;
        c.revealed = true;
        const z = 1 / (c.z || 1);
        const dur = Math.max(1400, Math.min(3200, ((c.end || 0) - s.t) * 1000 * 0.7));
        for (const q of c.P) {
          camAnim(c, q.cam, [{ translate: camCur(q.cam, 'translate'), scale: camCur(q.cam, 'scale') }, { translate: '0px 0px', scale: z.toFixed(3) }], {
            duration: dur,
            easing: 'cubic-bezier(.33,0,.15,1)',
          });
        }
      }
      return;
    }
    if (c.shot === 'crane') camFollowTo(c, c.P[0].scr.w / 2, u.geo.y + dy, false, last ? 0 : gap, gap);
    else camFollowTo(c, u.geo.x + dx, u.geo.y + dy, false, last ? 0 : gap, gap);
    if (last) c.revealAt = Math.max(s.t + 0.55, (c.end || s.t + 2) - 1.0);
  }
  function camReveal(c: any) {
    if (!c || !c.follow || c.revealed) return;
    c.revealed = true;
    const z = 1 / (c.z || 1);
    for (const q of c.P) {
      camAnim(c, q.cam, [{ translate: camCur(q.cam, 'translate'), scale: camCur(q.cam, 'scale') }, { translate: '0px 0px', scale: z.toFixed(3) }], {
        duration: 900,
        easing: EASE,
      });
    }
  }

  const CV: any = { live: [], cam: { x: 0, y: 0 }, dir: null, n: 0, limit: 0, lastIdx: -9 };
  function canvasClear() {
    for (const o of CV.live) {
      o.c.bg = false;
      o.c.noCanvas = true;
      retire(o.c);
    }
    CV.live = [];
    CV.cam = { x: 0, y: 0 };
    CV.dir = null;
    CV.n = 0;
    S.canvasMove = null;
  }

  const DIVE_CH = /[OoAaRrPpBbDdQqegG04689@&ОоАаРрВвФфЯяЮю]/;
  function counterOf(span: HTMLElement, ch: string) {
    const cs = getComputedStyle(span);
    const w = span.offsetWidth;
    const h = span.offsetHeight;
    if (w < 4 || h < 4) return null;
    const k = Math.min(4, 140 / h);
    const cw = Math.ceil(w * k) + 8;
    const chH = Math.ceil(h * k) + 8;
    const cv = document.createElement('canvas');
    cv.width = cw;
    cv.height = chH;
    const x = cv.getContext('2d', { willReadFrequently: true });
    if (!x) return null;
    x.font = `${cs.fontStyle} ${cs.fontWeight} ${parseFloat(cs.fontSize) * k}px ${cs.fontFamily}`;
    const t = cs.textTransform === 'uppercase' ? ch.toUpperCase() : cs.textTransform === 'lowercase' ? ch.toLowerCase() : ch;
    const m = x.measureText(t);
    x.fillStyle = '#000';
    x.textBaseline = 'alphabetic';
    x.fillText(t, 4, 4 + m.fontBoundingBoxAscent);
    const a = x.getImageData(0, 0, cw, chH).data;
    const N = cw * chH;
    const lab = new Int32Array(N);
    for (let i = 0; i < N; i++) lab[i] = a[i * 4 + 3] > 110 ? -1 : 0;
    const fill = (s0: number, id: number) => {
      const st = [s0];
      lab[s0] = id;
      let n = 0;
      let sx = 0;
      let sy = 0;
      let x0 = 1e9;
      let y0 = 1e9;
      let x1 = -1;
      let y1 = -1;
      while (st.length) {
        const p = st.pop()!;
        const px = p % cw;
        const py = (p / cw) | 0;
        n++;
        sx += px;
        sy += py;
        if (px < x0) x0 = px;
        if (px > x1) x1 = px;
        if (py < y0) y0 = py;
        if (py > y1) y1 = py;
        for (const q of [px > 0 ? p - 1 : -1, px < cw - 1 ? p + 1 : -1, py > 0 ? p - cw : -1, py < chH - 1 ? p + cw : -1]) {
          if (q >= 0 && lab[q] === 0) {
            lab[q] = id;
            st.push(q);
          }
        }
      }
      return { n, sx, sy, bw: x1 - x0 + 1, bh: y1 - y0 + 1 };
    };
    fill(0, 1);
    let best: any = null;
    let id = 2;
    for (let i = 0; i < N; i++) {
      if (lab[i] === 0) {
        const r = fill(i, id++);
        if (r.n > 40 && (!best || r.n > best.n)) best = r;
      }
    }
    if (!best) return null;
    const round = best.n / (best.bw * best.bh);
    const aspect = Math.min(best.bw, best.bh) / Math.max(best.bw, best.bh);
    if (round < 0.6 || aspect < 0.45) return null;
    return { fx: (best.sx / best.n - 4) / k / w, fy: (best.sy / best.n - 4) / k / h, r: (Math.min(best.bw, best.bh) * 0.45) / k };
  }

  function diveMaybe(c: any) {
    try {
      const L = S.lines[S.idx];
      if (!L || !L.text || c.isTitle || !c.end || S.low || !c.P?.[0] || !stageEl) return false;
      const prev = S.lines[S.idx - 1];
      const secK = (x: any) => (x && x.sec ? x.sec.type + x.sec.num : '');
      const newSec = prev && L.sec && secK(L) !== secK(prev);
      const intoBig = L.sec && (L.sec.type === 'chorus' || L.sec.type === 'bridge');
      const breath = prev && L.t - prev.t >= 2.6;
      if (!(newSec && intoBig) && !(breath && !L.sec)) return false;
      if (S.lastDiveT != null && Math.abs(L.t - S.lastDiveT) < 45) return false;
      if (hashStr(L.text + '|dive' + S.idx) % 100 >= 60) return false;

      const st = stageEl.getBoundingClientRect();
      const cands = c.U.filter((u: any) => !u.deco && u.geo && u.on && !u.el.classList.contains('ghost') && u.el.style.visibility !== 'hidden');
      cands.sort((a: any, b: any) => b.geo.fs - a.geo.fs);
      for (const u of cands.slice(0, 4)) {
        const full = u.el.textContent || '';
        const pos: number[] = [];
        for (let j = 0; j < full.length && pos.length < 6; j++) if (DIVE_CH.test(full[j])) pos.push(j);
        for (const gp of pos) {
          const walker = document.createTreeWalker(u.el, NodeFilter.SHOW_TEXT);
          let tn: Text | null = null;
          let acc = 0;
          let j = -1;
          while ((tn = walker.nextNode() as Text | null)) {
            const n = tn.nodeValue?.length || 0;
            if (gp < acc + n) {
              j = gp - acc;
              break;
            }
            acc += n;
          }
          if (!tn || j < 0 || !tn.nodeValue) continue;
          const ch = tn.nodeValue[j];
          const sp = document.createElement('span');
          sp.style.display = 'inline-block';
          const after = j ? tn.splitText(j) : tn;
          if (after.nodeValue && after.nodeValue.length > 1) after.splitText(1);
          after.parentNode!.insertBefore(sp, after);
          sp.appendChild(after);
          const co = counterOf(sp, ch);
          const R = sp.getBoundingClientRect();
          const ratio = R.width / Math.max(1, sp.offsetWidth);
          if (!co || co.r * ratio < 12 || R.right < st.left || R.left > st.right || R.bottom < st.top || R.top > st.bottom) {
            sp.replaceWith(...sp.childNodes);
            u.el.normalize();
            continue;
          }
          const cx = R.left - st.left + co.fx * R.width;
          const cy = R.top - st.top + co.fy * R.height;
          const r0 = co.r * ratio;
          const far = Math.max(Math.hypot(cx, cy), Math.hypot(st.width - cx, cy), Math.hypot(cx, st.height - cy), Math.hypot(st.width - cx, st.height - cy));
          const Z = Math.min(140, (far / r0) * 2.2);
          if (Z < 4) {
            sp.replaceWith(...sp.childNodes);
            u.el.normalize();
            continue;
          }
          const dur = 1000;
          const ease = 'cubic-bezier(.4,0,.2,1)';
          const K = 10;
          const E = Math.min(6, Z);
          const sc: number[] = [];
          const ex: number[] = [];
          const lt: number[] = [];
          for (let k = 0; k <= K; k++) {
            const z = Math.pow(Z, k / K);
            const e = Math.min(E, z);
            sc.push(z);
            ex.push(e);
            lt.push(z / e);
          }
          c.g.style.zIndex = '4';
          for (const q of c.P) {
            q.exit.style.transformOrigin = `${(cx - q.scr.x).toFixed(1)}px ${(cy - q.scr.y).toFixed(1)}px`;
            q.exit.animate(ex.map((e, k) => ({ transform: `scale(${e.toFixed(3)})`, offset: k / K })), { duration: dur, easing: ease, fill: 'forwards' });
          }
          for (const o of c.U) {
            if (o !== u) {
              o.el.animate(
                [{ opacity: getComputedStyle(o.el).opacity }, { opacity: 1, offset: 0.3 }, { opacity: 0, offset: 0.68 }, { opacity: 0 }],
                { duration: dur, easing: ease, fill: 'forwards' },
              );
            }
          }
          const fade = [{ opacity: 1 }, { opacity: 1, offset: 0.3 }, { opacity: 0, offset: 0.68 }, { opacity: 0 }];
          for (const n of [sp.previousSibling, sp.nextSibling]) {
            if (n && n.nodeType === 3 && n.nodeValue) {
              const w = document.createElement('span');
              (n as ChildNode).replaceWith(w);
              w.appendChild(n);
              w.animate(fade, { duration: dur, easing: ease, fill: 'forwards' });
            }
          }
          for (const w of u.el.querySelectorAll('.ws,.l')) {
            if (!w.contains(sp)) w.animate(fade, { duration: dur, easing: ease, fill: 'forwards' });
          }
          sp.style.transformOrigin = `${(co.fx * 100).toFixed(2)}% ${(co.fy * 100).toFixed(2)}%`;
          sp.animate(
            lt.map((s, k) => ({ transform: `scale(${s.toFixed(3)})`, opacity: k / K > 0.8 ? Math.max(0, 1 - (k / K - 0.8) * 5) : 1, offset: k / K })),
            { duration: dur, easing: ease, fill: 'forwards' },
          );
          S.dive = { cx, cy, r0, Z, sc, dur, ease, at: performance.now(), idx: S.idx };
          S.lastDiveT = L.t;
          setTimeout(() => {
            c.g.style.transition = 'opacity .3s';
            c.g.style.opacity = '0';
            setTimeout(() => c.g.remove(), 320);
          }, dur);
          return true;
        }
      }
      return false;
    } catch {
      return false;
    }
  }

  function lineRects(c: any) {
    return c.P.map((q: any) => {
      const br = q.exit.parentNode.getBoundingClientRect();
      let x0 = 1e9;
      let y0 = 1e9;
      let x1 = -1e9;
      let y1 = -1e9;
      for (const u of c.U) {
        if (!u.geo || u.el.classList.contains('ghost') || u.el.style.visibility === 'hidden') continue;
        const r = u.el.getBoundingClientRect();
        if (!r.width) continue;
        x0 = Math.min(x0, r.left - br.left);
        y0 = Math.min(y0, r.top - br.top);
        x1 = Math.max(x1, r.right - br.left);
        y1 = Math.max(y1, r.bottom - br.top);
      }
      return x1 > x0 ? { x0, y0, x1, y1 } : null;
    });
  }

  function canvasKeep(c: any) {
    const i = S.idx;
    const L = S.lines[i];
    const prev = S.lines[i - 1];
    const secK = (x: any) => (x && x.sec ? x.sec.type + x.sec.num : '');
    const clear = c.isTitle || !c.end || !L || !L.text || !prev || CV.lastIdx !== i - 1 || L.t - prev.t > 4.2 || secK(L) !== secK(prev) || CV.n >= CV.limit || S.low;
    if (clear) {
      canvasClear();
      CV.lastIdx = i;
      CV.n = 0;
      CV.limit = 2 + (hashStr((L?.text || '') + '|cv') % 4);
      return false;
    }
    if (!CV.live.find((o: any) => o.c === c)) CV.live.push({ c, x: CV.cam.x, y: CV.cam.y, rects: lineRects(c) });
    c.bg = true;
    const dirs = [
      [1, 0],
      [0, 1],
      [-1, 0],
      [0.8, 0.8],
      [-0.8, 0.8],
      [0.8, -0.8],
      [0, -1],
    ];
    const h = hashStr(L.text + '|dir' + i);
    let d = dirs[h % dirs.length];
    if (CV.dir && d[0] === -CV.dir[0] && d[1] === -CV.dir[1]) d = dirs[(h + 1) % dirs.length];
    CV.dir = d;
    const from = { ...CV.cam };
    const to = { x: CV.cam.x + d[0] * 0.8, y: CV.cam.y + d[1] * 0.72 };
    CV.cam = to;
    CV.n++;
    CV.lastIdx = i;
    S.canvasMove = { from, to };
    while (CV.live.length > 2) {
      const o = CV.live.shift();
      o.c.g.style.transition = 'opacity .8s ease';
      o.c.g.style.opacity = '0';
      setTimeout(() => o.c.g.remove(), 850);
    }
    return true;
  }

  function canvasArrange(C: any) {
    const m = S.canvasMove;
    S.canvasMove = null;
    if (!m) return;
    for (const q of C.P) {
      const a = `${((m.to.x - m.from.x) * q.scr.w).toFixed(1)}px ${((m.to.y - m.from.y) * q.scr.h).toFixed(1)}px`;
      q.exit.animate([{ translate: a }, { translate: '0px 0px' }], { duration: 750, easing: EASE });
    }
    const n = CV.live.length;
    CV.live.forEach((o: any, k: number) => {
      const age = n - k;
      const op = age === 1 ? 0.22 : 0.08;
      const sc = age === 1 ? 0.62 : 0.45;
      o.c.g.style.transition = 'opacity .8s ease';
      o.c.g.style.opacity = String(op);
      C.P.forEach((q: any, qi: number) => {
        const pq = o.c.P[qi];
        if (!pq) return;
        const W0 = q.scr.w;
        const H0 = q.scr.h;
        const r = o.rects[qi];
        let nx0 = 1e9;
        let ny0 = 1e9;
        let nx1 = -1e9;
        let ny1 = -1e9;
        for (const u of C.U) {
          if (!u.geo || u.el.classList.contains('ghost')) continue;
          const w = u.el.offsetWidth * 0.5;
          const hh = u.el.offsetHeight * 0.5;
          nx0 = Math.min(nx0, u.geo.x - w);
          nx1 = Math.max(nx1, u.geo.x + w);
          ny0 = Math.min(ny0, u.geo.y - hh);
          ny1 = Math.max(ny1, u.geo.y + hh);
        }
        const pad = Math.min(W0, H0) * 0.05;
        nx0 -= pad;
        ny0 -= pad;
        nx1 += pad;
        ny1 += pad;
        let tx = (o.x - CV.cam.x) * W0;
        let ty = (o.y - CV.cam.y) * H0;
        if (r) {
          const cx = (r.x0 + r.x1) / 2;
          const cy = (r.y0 + r.y1) / 2;
          const hw = ((r.x1 - r.x0) / 2) * sc;
          const hh = ((r.y1 - r.y0) / 2) * sc;
          pq.exit.style.transformOrigin = `${cx.toFixed(1)}px ${cy.toFixed(1)}px`;
          let dx = cx + tx - (nx0 + nx1) / 2;
          let dy = cy + ty - (ny0 + ny1) / 2;
          const L = Math.hypot(dx, dy) || 1;
          dx /= L;
          dy /= L;
          if (Math.abs(dx) < 0.15 && Math.abs(dy) < 0.15) {
            dx = CV.dir ? -CV.dir[0] : 1;
            dy = CV.dir ? -CV.dir[1] : 0;
          }
          for (let t = 0; t < 40; t++) {
            const X = cx + tx;
            const Y = cy + ty;
            if (X + hw < nx0 || X - hw > nx1 || Y + hh < ny0 || Y - hh > ny1) break;
            tx += dx * W0 * 0.03;
            ty += dy * H0 * 0.03;
          }
          if (age > 1) {
            const nb = CV.live[k + 1];
            if (nb?.place?.[qi]) {
              const b = nb.place[qi];
              for (let t = 0; t < 30; t++) {
                const X = cx + tx;
                const Y = cy + ty;
                if (X + hw < b.x0 || X - hw > b.x1 || Y + hh < b.y0 || Y - hh > b.y1) break;
                tx += dx * W0 * 0.03;
                ty += dy * H0 * 0.03;
              }
            }
          }
          (o.place = o.place || [])[qi] = { x0: cx + tx - hw, x1: cx + tx + hw, y0: cy + ty - hh, y1: cy + ty + hh };
        }
        const cs = getComputedStyle(pq.exit);
        const fromT = cs.translate === 'none' ? '0px 0px' : cs.translate;
        const fromS = cs.scale === 'none' ? '1' : cs.scale;
        if (pq.cv) {
          try {
            pq.cv.commitStyles();
          } catch {}
          pq.cv.cancel();
        }
        const toT = `${tx.toFixed(1)}px ${ty.toFixed(1)}px`;
        pq.exit.style.translate = toT;
        pq.exit.style.scale = String(sc);
        pq.cv = pq.exit.animate([{ translate: fromT, scale: fromS }, { translate: toT, scale: String(sc) }], { duration: 750, easing: EASE });
      });
    });
  }

  // --- Word FX ---
  const WORD_FX: [RegExp, string][] = [
    [/^(fall|falls|falling|fell|drop|drops|dropping|down|sink|sinking|crash|падает|падаю|упал|вниз|рухнул)$/i, 'fall'],
    [/^(rise|rising|rose|up|high|higher|fly|flying|float|sky|heaven|вверх|небо|лечу|летим|высоко|взлетаю)$/i, 'rise'],
    [/^(spin|spinning|turn|turning|around|twist|round|roll|circle|world|кружит|кружится|круг|вокруг|вертится)$/i, 'spin'],
    [/^(shake|shaking|tremble|shiver|rage|angry|fire|burn|burning|crazy|огонь|горит|пылает|дрожь|безумие)$/i, 'shake'],
    [/^(explode|exploding|boom|bang|blow|burst|blast|bomb|pop|взрыв|бум|бам|рвёт)$/i, 'boom'],
    [/^(whisper|whispers|quiet|small|little|soft|softly|shh|tiny|silent|silence|тихо|тише|шёпот|шепчу|тишина)$/i, 'small'],
    [/^(loud|louder|big|bigger|huge|scream|screaming|shout|giant|massive|forever|громко|громче|крик|кричу|навсегда)$/i, 'big'],
    [/^(fade|fading|gone|disappear|vanish|away|lost|goodbye|ghost|empty|исчез|пропал|прощай|пусто|тень)$/i, 'fade'],
    [/^(stretch|long|longer|slow|slowly|wait|waiting|медленно|долго|жду|тянется)$/i, 'stretch'],
    [/^(heart|love|loving|beat|beating|pulse|alive|сердце|любовь|люблю|пульс|бьётся)$/i, 'pulse'],
  ];

  function impactFlash(x: number, y: number) {
    if (!lightEl) return;
    lightEl.style.transform = `translate(${x.toFixed(0)}px,${y.toFixed(0)}px)`;
    if (S.flashes) {
      S.fxAnim = true;
      const a = lightEl.animate(
        [
          { opacity: 1, scale: 0.4 },
          { opacity: +S.fxBase || 0.28, scale: 1.3 },
        ],
        { duration: 650, easing: 'cubic-bezier(.1,.8,.3,1)' },
      );
      a.onfinish = () => {
        S.fxAnim = false;
        if (lightEl) lightEl.style.opacity = S.fxBase || '0.28';
      };
    }
  }

  function wordFx(s: any) {
    if (S.low || !S.react) return;
    const w = (s.w || '').toLowerCase().replace(/[^\p{L}']/gu, '');
    const el = s.el as HTMLElement;
    const R = S.react;
    let kind: string | null = null;
    for (const [re, k] of WORD_FX) {
      if (re.test(w)) {
        kind = k;
        break;
      }
    }
    const hold = s.next != null ? Math.max(0, s.next - s.t) : 0;
    const A = (kf: Keyframe[], o: KeyframeAnimationOptions) => el.animate(kf, Object.assign({ easing: 'cubic-bezier(.2,.8,.3,1)' }, o));
    switch (kind) {
      case 'fall':
        A([{ translate: '0 -.7em', rotate: '-6deg' }, { translate: '0 .12em', rotate: '3deg', offset: 0.7 }, { translate: '0 0', rotate: '0deg' }], {
          duration: 700,
          easing: 'cubic-bezier(.5,0,.5,1.4)',
        });
        return;
      case 'rise':
        A([{ translate: '0 .6em', opacity: 0.3 }, { translate: '0 -.08em', opacity: 1, offset: 0.7 }, { translate: '0 0' }], { duration: 1100 });
        return;
      case 'spin':
        A([{ rotate: '-360deg', scale: 0.6 }, { rotate: '0deg', scale: 1 }], { duration: 800 });
        return;
      case 'shake':
        A(
          [
            { translate: '0 0' },
            { translate: '-.05em .02em' },
            { translate: '.05em -.02em' },
            { translate: '-.04em 0' },
            { translate: '.04em .02em' },
            { translate: '-.02em 0' },
            { translate: '0 0' },
          ],
          { duration: 450, iterations: 2, easing: 'linear' },
        );
        return;
      case 'boom': {
        A([{ scale: 2.1, opacity: 0.2 }, { scale: 0.92, opacity: 1, offset: 0.55 }, { scale: 1 }], { duration: 650 });
        const r = el.getBoundingClientRect();
        impactFlash(r.left + r.width / 2, r.top + r.height / 2);
        return;
      }
      case 'small':
        A([{ scale: 1 }, { scale: 0.78, opacity: 0.75 }], { duration: 600, fill: 'forwards' });
        return;
      case 'big':
        A([{ scale: 1.55 }, { scale: 1 }], { duration: 700, easing: 'cubic-bezier(.2,1.4,.4,1)' });
        return;
      case 'fade':
        A([{ opacity: 1 }, { opacity: 0.35 }], { duration: Math.max(900, hold * 1000), fill: 'forwards', easing: 'ease-in' });
        return;
      case 'stretch':
        A([{ scale: '1.7 1' }, { scale: '1 1' }], { duration: Math.max(700, hold * 900), easing: 'cubic-bezier(.2,.9,.3,1)' });
        return;
      case 'pulse':
        A([{ scale: 1 }, { scale: 1.18 }, { scale: 1 }, { scale: 1.12 }, { scale: 1 }], { duration: 900, easing: 'ease-in-out' });
        return;
    }
    if (hold > 0.75) {
      A([{ scale: 1 }, { scale: 1 + Math.min(0.16, hold * 0.05) * R + 0.03 }], { duration: hold * 1000, easing: 'cubic-bezier(.3,0,.3,1)', fill: 'forwards' });
    }
  }

  // --- Build & Retire ---
  function entryLead(u: any) {
    let d = 0;
    try {
      if (u.kf) d = (u.kfDur || 0) / 1000;
      else {
        const cs = getComputedStyle(u.el);
        const ds = cs.transitionDuration.split(',').map(parseFloat);
        const dl = cs.transitionDelay.split(',').map(parseFloat);
        for (let i = 0; i < ds.length; i++) d = Math.max(d, (ds[i] || 0) * 0.55 + (dl[i] || 0));
      }
    } catch {}
    return Math.max(0, Math.min(0.5, d));
  }

  function build(words: string[], times: number[], lineT: number, lineDur: number, custom?: UnitSpec[]) {
    if (!stageEl) return null;
    const g = document.createElement('div');
    g.className = 'grp';
    const parts = custom ? [{ scr: S.scene, units: custom }] : compose(words);
    const U: any[] = [];
    const spans: any[] = [];
    const P: any[] = [];
    let th = pickTheme();
    if (THEMES[th]?.letters && RTL.test(words.join(' '))) th = 'fade';
    const TH = THEMES[th];
    const fast = lineDur && lineDur < 2.4 ? Math.max(0.28, lineDur / 2.4) : 1;

    for (const part of parts) {
      const sc = part.scr;
      const box = document.createElement('div');
      const exit = document.createElement('div');
      const cam = document.createElement('div');
      box.className = 'box';
      exit.className = 'exit';
      cam.className = 'cam';
      Object.assign(box.style, { left: sc.x + 'px', top: sc.y + 'px', width: sc.w + 'px', height: sc.h + 'px' });
      box.appendChild(exit);
      exit.appendChild(cam);
      g.appendChild(box);
      P.push({ scr: sc, exit, cam });

      for (const u of part.units) {
        const el = document.createElement('div');
        el.className = 'u ' + u.font + ' ' + (u.mods || '');
        el.style.fontSize = u.fs + 'px';
        if (u.deco) {
          if ((u.mods || '').includes('mirror')) {
            const sp = document.createElement('span');
            sp.style.cssText = 'display:inline-block;transform:scaleY(-1);-webkit-mask-image:linear-gradient(to top,#000,transparent 85%)';
            sp.textContent = u.text || '';
            el.appendChild(sp);
          } else {
            el.textContent = u.text || '';
          }
        } else {
          if (RTL.test(words.join(' '))) el.dir = 'rtl';
          u.ids!.forEach((id, j) => {
            const sp = document.createElement('span');
            sp.className = 'ws';
            sp.textContent = words[id];
            el.appendChild(sp);
            if (j < u.ids!.length - 1) el.appendChild(document.createTextNode(CJK.test(words[id]) ? '' : ' '));
            spans.push({ el: sp, t: times[id], w: words[id], i: id, next: times[id + 1] ?? null });
          });
        }
        const fr = inScreen(sc, () => TH.in(u, U.length));
        el.classList.add('t-' + th);
        if (fast < 1) {
          el.style.transitionDuration = (0.7 * fast).toFixed(2) + 's';
          el.style.transitionDelay = '0s';
          el.style.animationDuration = (0.45 * fast).toFixed(2) + 's';
        }
        const pre = fr.ex ? 'perspective(1600px) ' : '';
        const post = fr.ex ? ' ' + fr.ex : '';
        const postF = fr.ex ? ' ' + fr.id : '';
        el.style.transform = pre + T(fr.x, fr.y, fr.r, fr.s) + post;
        el.style.opacity = '0';
        if (th === 'wipe' || th === 'rise' || th === 'split' || th === 'iris') {
          el.addEventListener('transitionend', (ev) => {
            if (ev.propertyName === 'clip-path' && el.classList.contains('on')) el.style.clipPath = 'none';
          });
        }
        if (TH.letters && !u.deco) {
          let li = 0;
          for (const sp of el.querySelectorAll('.ws')) {
            const txt = sp.textContent || '';
            const trail = /\s$/.test(txt);
            sp.textContent = '';
            for (const ch of txt.trimEnd()) {
              const l = document.createElement('span');
              l.className = 'l';
              l.textContent = ch;
              l.style.setProperty('--i', String(li++ % 14));
              sp.appendChild(l);
            }
            if (trail) sp.appendChild(document.createTextNode(' '));
          }
        }
        cam.appendChild(el);
        const key = u.deco ? null : u.ids!.map((i) => words[i]).join(' ').toLowerCase().replace(/[^\p{L}\p{N}' ]/gu, '');
        const rec: any = {
          el,
          t: u.deco ? lineT : Math.min(...u.ids!.map((i) => times[i])),
          final: pre + T(u.x, u.y, u.r || 0, 1) + postF,
          from: el.style.transform,
          op: u.op ?? 1,
          on: false,
          key,
          deco: !!u.deco,
          theta: u.theta,
          geo: { x: u.x, y: u.y, r: u.r || 0, fs: u.fs },
        };
        const old = S.carryFrom && key && S.carryFrom.find((o: any) => o.key === key && o.on && !o.used);
        if (old && S.carry && !fr.ex) {
          old.used = true;
          old.el.style.visibility = 'hidden';
          rec.from = T(old.geo.x, old.geo.y, old.geo.r, old.geo.fs / u.fs);
          el.style.transform = rec.from;
          el.style.opacity = '1';
          el.classList.remove('t-' + th);
          el.classList.add('t-carry', 'carried');
          rec.t = lineT;
        }
        if (th === 'collide' && !u.deco && !el.classList.contains('carried')) rec.collide = true;
        U.push(rec);
      }
    }

    if (th === 'collide') {
      const C = U.filter((r) => r.collide);
      const sc = parts[0].scr;
      const dur = Math.round(1000 * Math.max(0.45, fast));
      C.forEach((r, k) => {
        const mate = C[k ^ 1] || null;
        const g0 = r.geo;
        const mid = mate ? { x: (g0.x + mate.geo.x) / 2, y: (g0.y + mate.geo.y) / 2 } : { x: sc.w / 2, y: g0.y };
        const dir = Math.sign(g0.x - mid.x) || (k % 2 ? 1 : -1);
        const st = T(mid.x + dir * sc.w * 0.75, mid.y + (g0.y - mid.y) * 0.3, g0.r, 1);
        const hit = T(mid.x + dir * sc.w * 0.012, mid.y, g0.r, 0.55) + ' scale(.6,1.35)';
        const over = T(g0.x, g0.y, g0.r, 1.16) + ' scale(1.12,.9)';
        const fin = T(g0.x, g0.y, g0.r, 1) + ' scale(1,1)';
        r.kf = [
          { transform: st + ' scale(1,1)', offset: 0, easing: 'cubic-bezier(.5,0,.9,.5)' },
          { transform: hit, offset: 0.42, easing: 'cubic-bezier(.1,.8,.3,1)' },
          { transform: over, offset: 0.72, easing: 'cubic-bezier(.3,0,.3,1)' },
          { transform: fin, offset: 1 },
        ];
        r.kfDur = dur;
        r.final = fin;
        r.t = lineT;
        r.el.classList.add('carried');
        r.el.style.transform = st + ' scale(1,1)';
        r.impact = { x: sc.x + mid.x, y: sc.y + mid.y, at: dur * 0.42 };
      });
    }

    stageEl.appendChild(g);
    void g.offsetWidth;

    if (S.dive && (S.dive.idx !== S.idx || performance.now() - S.dive.at > 1500)) S.dive = null;
    if (S.dive) {
      const d = S.dive;
      S.dive = null;
      const K = d.sc.length - 1;
      const at = `at ${d.cx.toFixed(1)}px ${d.cy.toFixed(1)}px`;
      g.style.clipPath = `circle(${d.r0.toFixed(1)}px ${at})`;
      const a = g.animate(d.sc.map((s: number, k: number) => ({ clipPath: `circle(${(d.r0 * s).toFixed(1)}px ${at})`, offset: k / K })), {
        duration: d.dur,
        easing: d.ease,
      });
      a.onfinish = () => {
        g.style.clipPath = '';
      };
    }

    const follow = camEff() === 'follow' && S.followZ > 0;
    const C: any = { g, P, U, spans, hot: null, th, fast, follow, z: S.followZ, shot: S.camShot || 'follow', end: lineDur ? lineT + lineDur : 0, start: lineT, isTitle: lineT < -1e8 };
    if (follow) camFollowStart(C);
    if (journey() && S.canvasMove) canvasArrange(C);
    if (streamOn() && S.pathLine) pathArrange(C);
    return C;
  }

  function retire(c: any) {
    if (!c) return;
    try {
      if (c.U) {
        for (const u of c.U) {
          if (!u.on && !u.deco) {
            u.on = true;
            u.el.style.transform = u.final;
            u.el.style.opacity = String(u.op);
            u.el.classList.add('on');
          }
        }
      }
      if (c.spans) for (const sp of c.spans) sp.el.classList.add('on');
    } catch {}
    if (ST.live.length) streamClear();
    if (CV.live.length) canvasClear();
    for (const { scr, exit } of c.P) {
      if (c.fast < 1) exit.style.transitionDuration = (0.38 * c.fast).toFixed(2) + 's';
      S.exitFast = c.fast < 1 ? Math.max(0.4, c.fast * 0.85) : 1;
      const ms = inScreen(scr, () => (THEMES[c.th] || THEMES.slam).out(exit, scr));
      if (ms) c.exitMs = Math.max(c.exitMs || 0, ms);
    }
    c.g.style.transition = 'opacity 0.44s cubic-bezier(0.22, 1, 0.36, 1), transform 0.44s cubic-bezier(0.22, 1, 0.36, 1), filter 0.44s ease';
    c.g.style.opacity = '0';
    c.g.style.transform = 'scale(0.96)';
    c.g.style.filter = 'blur(4px)';
    setTimeout(() => c.g.remove(), Math.max(460, Math.min(720, (c.exitMs || 420) + 60)));
  }

  function addAdlib(c: any, text: string) {
    if (!c || !c.P[0]) return;
    const sc = S.scene;
    const cam = c.P[0].cam;
    const el = document.createElement('div');
    const fs = Math.max(14, Math.min(sc.h * 0.035, (sc.w * 0.5) / Math.max(4, text.length) * 1.6));
    el.className = 'u adlib on';
    el.textContent = '(' + text + ')';
    el.style.fontSize = fs + 'px';
    const pts = c.U.filter((u: any) => !u.el.classList.contains('ghost')).map((u: any) => u.geo);
    const corners = [
      [0.93, 0.1],
      [0.07, 0.1],
      [0.93, 0.9],
      [0.07, 0.9],
    ];
    let best = corners[0];
    let bd = -1;
    for (const [cx, cy] of corners) {
      const d = Math.min(...pts.map((g: any) => Math.hypot(g.x - cx * sc.w, (g.y - cy * sc.h) * 1.6)), 1e9);
      if (d > bd) {
        bd = d;
        best = [cx, cy];
      }
    }
    const x = best[0] * sc.w;
    const y = best[1] * sc.h;
    el.style.transform = T(x, y, 0, 1);
    el.style.transformOrigin = x > sc.w / 2 ? '100% 50%' : '0 50%';
    el.style.translate = x > sc.w / 2 ? '-50% 0' : '50% 0';
    el.style.opacity = '0';
    el.style.transition = 'opacity .6s .3s';
    cam.appendChild(el);
    requestAnimationFrame(() => (el.style.opacity = '0.55'));
  }

  function showBreak(t0: number) {
    const words = [S.title || '♪', S.artist || ''].filter(Boolean);
    S.lineCtx = { k: 0 };
    const units = inScreen(S.scene, () => {
      const f = 'f-serif';
      const m = measure(words[0], f);
      const fs = Math.min((100 * W * 0.5) / m.w, H * 0.16);
      const th = (m.h * fs) / 100;
      const us: UnitSpec[] = [{ ids: [0], font: f, fs, x: W / 2, y: H * 0.48, r: 0, mods: 'ghost', op: 0.7, from: { x: W / 2, y: H * 0.5, r: 0, s: 1 } }];
      if (words[1]) {
        const mf = Math.min(H * 0.03, (100 * W * 0.4) / measure(words[1], 'f-mono').w);
        us.push({ ids: [1], font: 'f-mono', fs: mf, x: W / 2, y: H * 0.48 + th / 2 + mf * 1.6, r: 0, mods: '', op: 0.6, from: { x: W / 2, y: H * 0.5 + th, r: 0, s: 1 } });
      }
      return us;
    });
    const th0 = S.theme;
    S.theme = 'fade';
    S.cur = build(words, words.map(() => -1e9), t0, 0, units);
    S.theme = th0;
    if (S.cur) {
      S.cur.noHot = true;
      S.cur.isBreak = true;
    }
  }

  function showLine(i: number) {
    S.carryFrom = S.cur && !journey() && !streamOn() ? S.cur.U : null;
    retire(S.cur);
    S.cur = null;
    S.idx = i;
    let words: string[];
    let times: number[];
    let t0: number;
    if (i < 0) {
      if (!S.title) return;
      words = S.title.split(/\s+/).filter(Boolean);
      times = words.map(() => -1e9);
      t0 = -1e9;
      S.lineCtx = { first: true, k: 0 };
      S.region = null;
      S.sec = null;
    } else {
      const L = S.lines[i];
      const next = S.lines[i + 1];
      t0 = L.t;
      const gapBefore = i === 0 || !S.lines[i - 1].text || L.t - S.lines[i - 1].t > 3.2;
      const gapAfter = !next || !next.text || next.t - L.t > 4.5;
      let st = i;
      while (st > 0 && S.lines[st - 1].text && S.lines[st].t - S.lines[st - 1].t <= 3.2) st--;
      S.lineCtx = { first: gapBefore && !gapAfter, last: gapAfter && !gapBefore, k: i - st, dur: next ? next.t - L.t : 0, chorus: !!L.chorus, rep: L.rep || 0, adlib: L.adlib || null, adlibOnly: !!L.adlibOnly, text: L.text };
      if (!L.text) {
        S.region = null;
        showBreak(t0);
        return;
      }
      if (S.choreo && L.sec) {
        S.sec = L.sec;
        S.region = regionRect();
      } else {
        S.sec = null;
        S.region = null;
      }
      words = tokenize(L.text);
      times = L.wt && L.wt.length === words.length ? L.wt : wordTimes(words, t0, next ? next.t : t0 + 5);
    }
    if (S.carryFrom && i > 0 && S.lines[i - 1]?.text) {
      const k = (t: string) =>
        t
          .toLowerCase()
          .replace(/[^\p{L}\p{N} ]/gu, '')
          .split(/\s+/)
          .filter(Boolean);
      const a = k(S.lines[i - 1].text);
      const b = k(S.lines[i].text || '');
      const sh = b.filter((w) => a.includes(w)).length;
      if (b.length && sh / b.length > 0.6) S.carryFrom = null;
    }
    S.cur = build(words, times, t0, i >= 0 && S.lines[i + 1] ? S.lines[i + 1].t - t0 : 0);
    S.carryFrom = null;
    if (i >= 0 && S.lineCtx.adlib) addAdlib(S.cur, S.lineCtx.adlib);
  }

  function markSections(list: PrepLine[]) {
    const blocks: any[] = [];
    let cur: any = null;
    list.forEach((L, i) => {
      if (!L.text) {
        cur = null;
        return;
      }
      const prev = list[i - 1];
      if (!cur || !prev || !prev.text || L.t - prev.t > 3.6) {
        cur = { lines: [], start: L.t };
        blocks.push(cur);
      }
      cur.lines.push(L);
      cur.end = L.t;
    });
    const Tmax = list.length ? list[list.length - 1].t : 1;
    blocks.forEach((b) => {
      const c = b.lines.filter((l: PrepLine) => l.chorus).length;
      b.type = c / b.lines.length >= 0.5 ? 'chorus' : 'verse';
    });
    blocks.forEach((b, i) => {
      const n = blocks[i + 1];
      if (b.type === 'chorus' && n && n.type === 'chorus' && n.start - b.end < 7 && b.lines.length <= 4) b.type = 'pre';
    });
    blocks.forEach((b, i) => {
      const n = blocks[i + 1];
      if (b.type === 'verse' && n && n.type === 'chorus' && b.lines.length <= 3 && i > 0) b.type = 'pre';
    });
    let seen = 0;
    blocks.forEach((b) => {
      if (b.type === 'chorus') seen++;
      b.after = seen;
    });
    for (let i = blocks.length - 1; i >= 0; i--) {
      const b = blocks[i];
      if (b.type !== 'chorus' && b.after >= 2 && b.start > Tmax * 0.5) {
        b.type = 'bridge';
        break;
      }
    }
    const num: Record<string, number> = {};
    blocks.forEach((b) => {
      num[b.type] = (num[b.type] || 0) + 1;
      b.num = num[b.type];
      b.lines.forEach((L: PrepLine, k: number) => {
        L.sec = { type: b.type, num: b.num, i: k, n: b.lines.length, start: b.start, end: b.end };
      });
    });
  }

  function prepFlowlyLines(raw: LyricsLine[]): PrepLine[] {
    const synced = raw.filter((l) => l.timeMs !== null && l.text.trim());
    let base: PrepLine[];
    if (synced.length > 0) {
      base = synced.map((l) => ({
        t: (l.timeMs ?? 0) / 1000,
        text: l.text.trim(),
        wt: l.words && l.words.length > 0 ? l.words.map((w) => w.timeMs / 1000) : null,
      }));
    } else {
      const plain = raw.filter((l) => l.text.trim());
      if (plain.length === 0) return [];
      base = plain.map((l, i) => ({ t: 2 + i * 3.2, text: l.text.trim() }));
    }

    const out: PrepLine[] = [];
    for (const L0 of base) {
      const L: PrepLine = { ...L0 };
      const ad = [...(L.text || '').matchAll(/\(([^)]+)\)/g)].map((m) => m[1].trim()).filter(Boolean);
      if (ad.length) {
        const rest = L.text.replace(/\s*\([^)]*\)\s*/g, ' ').trim();
        if (rest) {
          L.text = rest;
          L.adlib = ad.join(' · ');
        } else {
          L.text = ad.join(' ');
          L.adlibOnly = true;
        }
      }
      const w = tokenize(L.text || '');
      if (w.length > 14) {
        const h = Math.ceil(w.length / 2);
        const nx = base[base.indexOf(L0) + 1];
        const end = nx ? nx.t : L.t + 6;
        const tMid = L.t + ((end - L.t) * w.slice(0, h).join(' ').length) / Math.max(1, w.join(' ').length);
        out.push({ ...L, text: w.slice(0, h).join(CJK.test(L.text) ? '' : ' ') });
        out.push({ ...L, t: tMid, text: w.slice(h).join(CJK.test(L.text) ? '' : ' '), adlib: null });
        continue;
      }
      out.push(L);
    }
    const key = (t: string) =>
      (t || '')
        .toLowerCase()
        .replace(/[^\p{L}\p{N} ]/gu, '')
        .trim();
    const cnt: Record<string, number> = {};
    for (const L of out) if (L.text) cnt[key(L.text)] = (cnt[key(L.text)] || 0) + 1;
    for (const L of out) L.chorus = !!(L.text && cnt[key(L.text)] > 1 && tokenize(L.text).length >= 2);
    const seen: Record<string, number> = {};
    for (const L of out) {
      if (L.text) {
        const k = key(L.text);
        L.rep = seen[k] || 0;
        seen[k] = L.rep + 1;
      }
    }
    markSections(out);
    const fin: PrepLine[] = [];
    out.forEach((L, i) => {
      fin.push(L);
      const n = out[i + 1];
      if (L.text && n && n.t - L.t > 9) {
        const said = Math.min(6, tokenize(L.text).length * 0.45 + 2.5);
        fin.push({ t: L.t + said, text: '', inst: true });
      }
    });
    return fin;
  }

  function resetStage() {
    try {
      streamClear();
    } catch {}
    try {
      canvasClear();
    } catch {}
    if (stageEl) stageEl.querySelectorAll('.grp').forEach((g) => g.remove());
    S.cur = null;
    S.idx = -99;
    S.lastDiveT = null;
  }

  function updateSize() {
    if (!rootEl) return;
    const rect = rootEl.getBoundingClientRect();
    W = Math.max(320, Math.round(rect.width || innerWidth));
    H = Math.max(240, Math.round(rect.height || innerHeight));
    S.scene = { x: 0, y: 0, w: W, h: H };
    rootEl.style.setProperty('--rw', W + 'px');
    rootEl.style.setProperty('--rh', H + 'px');
    rootEl.style.setProperty('--lsz', Math.round(Math.max(W, H) * 1.1) + 'px');
  }

  function drawLight() {
    if (!lightEl) return;
    const ctx = lightEl.getContext('2d');
    if (!ctx) return;
    ctx.clearRect(0, 0, 256, 256);
    const g = ctx.createRadialGradient(128, 128, 0, 128, 128, 128);
    g.addColorStop(0, S.accent);
    g.addColorStop(0.45, S.accent + '66');
    g.addColorStop(1, 'transparent');
    ctx.fillStyle = g;
    ctx.fillRect(0, 0, 256, 256);
  }

  // Sync props into S
  $effect(() => {
    const nextTitle = track?.title || '';
    const nextArtist = track?.artist || '';
    if (nextTitle !== S.title || nextArtist !== S.artist) {
      S.title = nextTitle;
      S.artist = nextArtist;
      resetStage();
      if (tickerEl && S.title) {
        const one = `${S.title} — `;
        tickerEl.textContent = one.repeat(6);
      }
    }
  });

  $effect(() => {
    const col = palette.primary || '#ff4d6d';
    S.accent = col;
    if (rootEl) rootEl.style.setProperty('--accent', col);
    drawLight();
  });

  $effect(() => {
    S.lines = prepFlowlyLines(lines);
    if (S.idx >= S.lines.length) resetStage();
  });

  $effect(() => {
    S.playing = isPlaying;
    if (isPlaying) {
      startKineticRaf();
    } else {
      stopKineticRaf();
      frameStep(performance.now());
    }
  });

  $effect(() => {
    const targetPos = positionSec + syncOffsetMs / 1000;
    const cur = S.basePos + (S.playing ? (performance.now() - S.baseT) / 1000 : 0);
    if (!S.playing || Math.abs(targetPos - cur) > 0.6) {
      S.basePos = targetPos;
      S.baseT = performance.now();
      if (!S.playing) frameStep(performance.now());
    }
  });

  $effect(() => {
    S.beat = beatEnergy;
  });

  let rafId = 0;
  function startKineticRaf() {
    if (rafId || !S.playing || (typeof document !== 'undefined' && document.hidden)) return;
    rafId = requestAnimationFrame(frame);
  }
  function stopKineticRaf() {
    if (rafId) {
      cancelAnimationFrame(rafId);
      rafId = 0;
    }
  }
  function frame(now: number) {
    rafId = 0;
    if (!S.playing || (typeof document !== 'undefined' && document.hidden)) return;
    frameStep(now);
    if (S.playing && (typeof document === 'undefined' || !document.hidden)) {
      rafId = requestAnimationFrame(frame);
    }
  }
  function frameStep(now: number) {
    S.beatS += (S.beat - S.beatS) * (S.beat > S.beatS ? 0.12 : 0.04);

    if (lightEl && S.playing) {
      const op = (0.18 + S.beatS * 0.42).toFixed(2);
      if (!S.fxAnim) lightEl.style.opacity = op;
      if (now - S.fxAimT > 700) {
        S.fxAimT = now;
        const lx = W * (0.28 + Math.sin(now / 2700) * 0.22);
        const ly = H * (0.35 + Math.cos(now / 3300) * 0.18);
        lightEl.style.transform = `translate(${lx.toFixed(0)}px,${ly.toFixed(0)}px)`;
      }
    }

    const p = S.basePos + (S.playing ? (now - S.baseT) / 1000 : 0);
    const lead = 0.5;
    let i = -1;
    for (let k = 0; k < S.lines.length; k++) {
      if (S.lines[k].t <= p + (k === 0 || (S.lines[k - 1] && S.lines[k].t - S.lines[k - 1].t > lead * 2.5) ? lead : 0)) {
        i = k;
      } else {
        break;
      }
    }
    if (i < S.idx && S.idx >= 0 && S.lines[S.idx] && p > S.lines[S.idx].t - 0.8) {
      i = S.idx;
    }
    if (i !== S.idx) {
      showLine(i);
    }

    const c = S.cur;
    if (!c) return;
    for (const u of c.U) {
      if (u.lead == null) u.lead = entryLead(u);
      const on = p + u.lead >= u.t;
      if (on !== u.on) {
        u.on = on;
        if (on && u.kf) {
          u.el.style.opacity = String(u.op);
          u.el.classList.add('on');
          const a = u.el.animate(u.kf, { duration: u.kfDur, fill: 'forwards' });
          a.onfinish = () => {
            u.el.style.transform = u.final;
            a.cancel();
          };
          if (u.impact && !c.flashed) {
            c.flashed = true;
            setTimeout(() => impactFlash(u.impact.x, u.impact.y), u.impact.at);
          }
          continue;
        }
        u.el.style.transform = on ? u.final : u.from;
        u.el.style.opacity = on ? String(u.op) : '0';
        u.el.classList.toggle('on', on);
      }
    }
    if (c.follow && c.revealAt && p >= c.revealAt) camReveal(c);
    let hot: any = null;
    for (const s of c.spans) {
      const on = p >= s.t;
      const vis = p + 0.12 >= s.t;
      if (on && !s.fired && !c.noHot) {
        s.fired = true;
        wordFx(s);
        if (c.follow) camFollowWord(c, s);
        else if (c.path) pathWord(c, s);
      }
      s.el.classList.toggle('on', vis);
      if (on && (!hot || s.t >= hot.t)) hot = s;
    }
    if (hot !== c.hot) {
      c.hot?.el.classList.remove('hot');
      hot?.el.classList.add('hot');
      c.hot = hot;
    }
  }

  onMount(() => {
    measEl = document.createElement('span');
    measEl.style.cssText = 'position:absolute;visibility:hidden;white-space:nowrap;font-size:100px;line-height:.9;left:-99999px;top:0;pointer-events:none';
    rootEl?.appendChild(measEl);
    updateSize();
    drawLight();
    const ro = new ResizeObserver(updateSize);
    if (rootEl) ro.observe(rootEl);
    const onVis = () => {
      if (document.hidden) stopKineticRaf();
      else startKineticRaf();
    };
    document.addEventListener('visibilitychange', onVis);
    startKineticRaf();
    return () => {
      ro.disconnect();
      document.removeEventListener('visibilitychange', onVis);
      stopKineticRaf();
    };
  });

  onDestroy(() => {
    if (rafId) cancelAnimationFrame(rafId);
    resetStage();
    measEl?.remove();
    measEl = null;
  });
</script>

<div class="kl-root" class:paused={!isPlaying} bind:this={rootEl}>
  <canvas class="kl-light" width="256" height="256" bind:this={lightEl}></canvas>
  <div class="kl-grain"></div>
  <div class="kl-tickbox">
    <div class="kl-ticker" bind:this={tickerEl}></div>
  </div>
  <div class="kl-stage" bind:this={stageEl}></div>
</div>

<style>
  .kl-root {
    position: absolute;
    inset: 0;
    overflow: hidden;
    pointer-events: none;
    --accent: #ff4d6d;
    --text: #f4f1ea;
    --glow: 0.12em;
    --rw: 100vw;
    --rh: 100vh;
    color: var(--text);
  }

  .kl-light {
    position: absolute;
    left: 0;
    top: 0;
    width: var(--lsz, 1600px);
    height: var(--lsz, 1600px);
    margin: calc(var(--lsz, 1600px) / -2) 0 0 calc(var(--lsz, 1600px) / -2);
    pointer-events: none;
    opacity: 0.25;
    mix-blend-mode: screen;
    will-change: transform, opacity;
    transition: transform 1.1s cubic-bezier(0.3, 0.8, 0.3, 1);
  }

  .kl-grain {
    position: absolute;
    inset: 0;
    transform: translateZ(0);
    opacity: 0.06;
    pointer-events: none;
    background-image: url("data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' width='160' height='160'><filter id='n'><feTurbulence baseFrequency='.9' numOctaves='2'/></filter><rect width='100%' height='100%' filter='url(%23n)'/></svg>");
  }

  .kl-tickbox {
    position: absolute;
    inset: 0;
    overflow: hidden;
    pointer-events: none;
  }

  .kl-ticker {
    position: absolute;
    left: 0;
    bottom: calc(var(--rh) * 0.04);
    white-space: nowrap;
    font: 900 calc(var(--rh) * 0.22) / 1 'Arial Narrow', 'Bahnschrift', 'SF Pro Display', -apple-system, sans-serif;
    text-transform: uppercase;
    color: transparent;
    -webkit-text-stroke: 1.5px rgba(255, 255, 255, 0.06);
    animation: klTick 90s linear infinite;
  }

  .kl-root.paused .kl-ticker {
    animation-play-state: paused;
  }

  @keyframes klTick {
    from {
      transform: translateX(0);
    }
    to {
      transform: translateX(-50%);
    }
  }

  .kl-stage {
    position: absolute;
    inset: 0;
    transition: opacity 0.6s;
  }

  .kl-root.paused .kl-stage {
    opacity: 0.32;
  }

  /* Строгие шрифты с поддержкой кириллицы (без рукописных/курсивных) */
  :global(.kl-root .f-cond) {
    font-family: 'Arial Narrow', 'Bahnschrift', 'Roboto Condensed', 'SF Pro Display', -apple-system, sans-serif;
    font-weight: 700;
    font-stretch: condensed;
    text-transform: uppercase;
    letter-spacing: -0.01em;
  }

  :global(.kl-root .f-black) {
    font-family: 'SF Pro Display', -apple-system, BlinkMacSystemFont, 'Segoe UI Black', 'Inter', sans-serif;
    font-weight: 900;
    letter-spacing: -0.04em;
  }

  :global(.kl-root .f-impact) {
    font-family: Impact, 'Arial Narrow', 'Bahnschrift', sans-serif;
    text-transform: uppercase;
  }

  :global(.kl-root .f-serif) {
    font-family: 'SF Pro Display', -apple-system, 'Segoe UI', 'Inter', sans-serif;
    font-style: normal;
    font-weight: 300;
    letter-spacing: 0.02em;
  }

  :global(.kl-root .f-mono) {
    font-family: 'Cascadia Mono', Consolas, 'SF Mono', monospace;
    text-transform: uppercase;
    letter-spacing: 0.35em;
    font-weight: 400;
  }

  :global(.kl-root .grp) {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }

  :global(.kl-root .box) {
    position: absolute;
    overflow: visible;
    will-change: transform;
  }

  :global(.kl-root .exit),
  :global(.kl-root .cam) {
    position: absolute;
    inset: 0;
    transform-origin: center;
  }

  :global(.kl-root .exit) {
    transition: transform 0.6s cubic-bezier(0.6, 0, 0.4, 1), opacity 0.55s ease 0.05s;
  }

  :global(.kl-root .cam) {
    animation: klDrift 40s ease-in-out infinite alternate;
  }

  .kl-root.paused :global(.cam) {
    animation-play-state: paused;
  }

  @keyframes klDrift {
    from {
      transform: rotate(-0.6deg) scale(1);
    }
    to {
      transform: rotate(0.6deg) scale(1.012);
    }
  }

  :global(.kl-root .u) {
    position: absolute;
    left: 0;
    top: 0;
    white-space: nowrap;
    line-height: 0.9;
  }

  :global(.kl-root .ws) {
    display: inline-block;
    opacity: 0;
    transition: opacity 0.15s;
  }

  :global(.kl-root .ws.on) {
    opacity: 1;
  }

  :global(.kl-root .ws.hot) {
    text-shadow: 0 0 var(--glow, 0.12em) color-mix(in srgb, var(--accent) 70%, transparent);
  }

  :global(.kl-root .adlib) {
    font-family: 'Cascadia Mono', Consolas, monospace;
    text-transform: lowercase;
    letter-spacing: 0.2em;
    opacity: 0.55;
  }

  :global(.kl-root .acc) {
    color: var(--accent-text, var(--accent));
  }

  :global(.kl-root .outline) {
    color: transparent;
    -webkit-text-stroke: max(1.5px, 0.018em) var(--text);
  }

  :global(.kl-root .outline.acc) {
    -webkit-text-stroke-color: var(--accent);
  }

  :global(.kl-root .ghost) {
    color: transparent;
    -webkit-text-stroke: max(1px, 0.012em) var(--text);
  }

  /* 22 Transition themes */
  :global(.kl-root .t-slam) { transition: transform 0.85s cubic-bezier(0.16, 1, 0.3, 1), opacity 0.3s 0.1s; }
  :global(.kl-root .t-drop) { transition: transform 0.9s cubic-bezier(0.34, 1.45, 0.6, 1), opacity 0.25s 0.1s; }
  :global(.kl-root .t-zoom) { transition: transform 0.7s cubic-bezier(0.2, 0.9, 0.25, 1), opacity 0.4s 0.05s; }
  :global(.kl-root .t-spin) { transition: transform 1s cubic-bezier(0.2, 1.2, 0.3, 1), opacity 0.35s 0.1s; }
  :global(.kl-root .t-fade) { transition: transform 1.4s cubic-bezier(0.2, 0.7, 0.2, 1), opacity 0.9s; }
  :global(.kl-root .t-wipe) { transition: clip-path 0.55s cubic-bezier(0.7, 0, 0.2, 1) 0.05s, opacity 0.01s 0.05s; clip-path: inset(0 100% 0 0); }
  :global(.kl-root .t-wipe.on) { clip-path: inset(-40% -12% -40% -12%); }
  :global(.kl-root .t-rise) { transition: clip-path 0.6s cubic-bezier(0.7, 0, 0.2, 1) 0.05s, transform 0.7s cubic-bezier(0.16, 1, 0.3, 1), opacity 0.01s 0.05s; clip-path: inset(100% 0 0 0); }
  :global(.kl-root .t-rise.on) { clip-path: inset(-40% -12% -40% -12%); }
  :global(.kl-root .t-glitch) { transition: opacity 0.01s; }
  :global(.kl-root .t-glitch.on) { animation: klGlitch 0.45s steps(1) both; }
  @keyframes klGlitch {
    0% { translate: -40px 6px; opacity: 0.9; }
    12% { translate: 28px -10px; }
    24% { translate: -14px 3px; opacity: 0.4; }
    36% { translate: 22px 0; opacity: 1; }
    48% { translate: -6px -4px; }
    60% { translate: 10px 2px; opacity: 0.6; }
    72% { translate: -3px 0; opacity: 1; }
    100% { translate: 0 0; }
  }
  :global(.kl-root .t-pop) { transition: transform 0.55s cubic-bezier(0.3, 1.8, 0.5, 1), opacity 0.15s 0.05s; }
  :global(.kl-root .t-gravity) { transition: transform 0.95s cubic-bezier(0.3, 1.35, 0.55, 1) 0.18s, opacity 0.01s 0.18s; }
  :global(.kl-root .t-carry) { transition: transform 0.75s cubic-bezier(0.65, 0, 0.25, 1), opacity 0.01s; }
  :global(.kl-root .t-collide) { transition: opacity 0.01s; }
  :global(.kl-root .carried .ws) { opacity: 0.4; }
  :global(.kl-root .carried .ws.on) { opacity: 1; }
  :global(.kl-root .t-flip),
  :global(.kl-root .t-swing) { transition: transform 0.8s cubic-bezier(0.2, 1.25, 0.35, 1), opacity 0.2s 0.05s; transform-origin: 50% 50%; backface-visibility: hidden; }
  :global(.kl-root .t-stretch) { transition: transform 0.6s cubic-bezier(0.15, 1.3, 0.3, 1), opacity 0.15s; }
  :global(.kl-root .t-squash) { transition: transform 0.5s cubic-bezier(0.3, 1.9, 0.5, 1), opacity 0.1s; }
  :global(.kl-root .t-rubber) { transition: transform 0.9s cubic-bezier(0.2, 2.2, 0.4, 0.8), opacity 0.1s; }
  :global(.kl-root .t-skew) { transition: transform 0.75s cubic-bezier(0.16, 1.15, 0.3, 1), opacity 0.2s 0.05s; }
  :global(.kl-root .t-fly) { transition: transform 1s cubic-bezier(0.12, 0.9, 0.25, 1), opacity 0.3s 0.1s; }
  :global(.kl-root .t-orbit) { transition: transform 1.1s cubic-bezier(0.25, 0.9, 0.3, 1), opacity 0.35s 0.1s; }
  :global(.kl-root .t-split) { transition: clip-path 0.6s cubic-bezier(0.7, 0, 0.2, 1) 0.05s, opacity 0.01s 0.05s; clip-path: inset(0 50% 0 50%); }
  :global(.kl-root .t-split.on) { clip-path: inset(-40% -12% -40% -12%); }
  :global(.kl-root .t-iris) { transition: clip-path 0.7s cubic-bezier(0.6, 0, 0.2, 1) 0.05s, transform 0.9s cubic-bezier(0.2, 0.8, 0.3, 1), opacity 0.01s 0.05s; clip-path: circle(0% at 50% 50%); }
  :global(.kl-root .t-iris.on) { clip-path: circle(110% at 50% 50%); }
  :global(.kl-root .t-cascade),
  :global(.kl-root .t-wave) { transition: opacity 0.01s; }
  :global(.kl-root .l) { display: inline-block; }
  :global(.kl-root .t-cascade .l) { opacity: 0; translate: 0 -0.7em; rotate: -12deg; transition: translate 0.45s cubic-bezier(0.2, 1.5, 0.4, 1), rotate 0.45s, opacity 0.15s; transition-delay: calc(var(--i) * 28ms); }
  :global(.kl-root .t-cascade .ws.on .l) { opacity: 1; translate: 0 0; rotate: 0deg; }
  :global(.kl-root .t-wave .l) { opacity: 0; translate: 0 0.55em; scale: 0.6; transition: translate 0.5s cubic-bezier(0.3, 1.6, 0.5, 1), scale 0.5s cubic-bezier(0.3, 1.6, 0.5, 1), opacity 0.2s; transition-delay: calc(var(--i) * 35ms); }
  :global(.kl-root .t-wave .ws.on .l) { opacity: 1; translate: 0 0; scale: 1; }
  :global(.kl-root .ex-glitch) { animation: klGlitchOut 0.3s steps(1) forwards; }
  @keyframes klGlitchOut {
    0% { translate: 0 0; }
    25% { translate: 30px -8px; opacity: 0.7; }
    50% { translate: -24px 6px; opacity: 0.9; }
    75% { translate: 12px 0; opacity: 0.3; }
    100% { translate: 0 0; opacity: 0; }
  }
</style>
