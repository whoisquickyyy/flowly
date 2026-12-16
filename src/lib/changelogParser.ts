export type ChangelogLang = 'ru' | 'en';

export type InlineSpan =
  | { kind: 'text' | 'bold' | 'italic' | 'code'; text: string }
  | { kind: 'link'; text: string; href: string };

export type ChangelogBlock =
  | { kind: 'heading'; level: 1 | 2 | 3; spans: InlineSpan[] }
  | { kind: 'category'; title: string }
  | { kind: 'item'; spans: InlineSpan[] }
  | { kind: 'paragraph'; spans: InlineSpan[] };

export interface ParsedChangelog {
  blocks: ChangelogBlock[];
  hasRu: boolean;
  hasEn: boolean;
  isBilingual: boolean;
  missingRequestedLang: boolean;
  resolvedLang: ChangelogLang;
}

export function detectDefaultUiLang(): ChangelogLang {
  if (typeof navigator !== 'undefined' && typeof navigator.language === 'string') {
    const lang = navigator.language.toLowerCase();
    if (lang.startsWith('en')) return 'en';
  }
  return 'ru';
}

function sanitizeHref(raw: string): string | null {
  const trimmed = raw.trim();
  if (/^https?:\/\/[^\s<>"]+$/i.test(trimmed)) {
    return trimmed;
  }
  return null;
}

export function parseInlineSpans(input: string): InlineSpan[] {
  const spans: InlineSpan[] = [];
  // Matches: [text](url), `code`, **bold**, *italic*, or bare https://... URL
  const tokenRe =
    /\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)|`([^`]+)`|\*\*([^*]+)\*\*|\*([^*]+)\*|(https?:\/\/[^\s<>)\]]+)/g;

  let lastIdx = 0;
  let m: RegExpExecArray | null;
  while ((m = tokenRe.exec(input)) !== null) {
    if (m.index > lastIdx) {
      spans.push({ kind: 'text', text: input.slice(lastIdx, m.index) });
    }
    if (m[1] !== undefined && m[2] !== undefined) {
      const href = sanitizeHref(m[2]);
      if (href) {
        spans.push({ kind: 'link', text: m[1], href });
      } else {
        spans.push({ kind: 'text', text: m[0] });
      }
    } else if (m[3] !== undefined) {
      spans.push({ kind: 'code', text: m[3] });
    } else if (m[4] !== undefined) {
      spans.push({ kind: 'bold', text: m[4] });
    } else if (m[5] !== undefined) {
      spans.push({ kind: 'italic', text: m[5] });
    } else if (m[6] !== undefined) {
      const href = sanitizeHref(m[6]);
      if (href) {
        spans.push({ kind: 'link', text: href, href });
      } else {
        spans.push({ kind: 'text', text: m[0] });
      }
    }
    lastIdx = m.index + m[0].length;
  }
  if (lastIdx < input.length) {
    spans.push({ kind: 'text', text: input.slice(lastIdx) });
  }
  return spans.length > 0 ? spans : [{ kind: 'text', text: input }];
}

const RU_MARKER_RE = /^(?:#{1,3}\s*)?(?:\*\*)?(?:русский|russian|ru)(?:\*\*)?:?$/i;
const EN_MARKER_RE = /^(?:#{1,3}\s*)?(?:\*\*)?(?:english|английский|en)(?:\*\*)?:?$/i;
const BRACKET_RU_RE = /^\[(?:ru|русский)\]$/i;
const BRACKET_EN_RE = /^\[(?:en|english)\]$/i;

export function splitBilingualChangelog(raw: string): {
  ru: string;
  en: string;
  neutral: string;
  hasRu: boolean;
  hasEn: boolean;
} {
  const lines = raw.split(/\r?\n/);
  const ruLines: string[] = [];
  const enLines: string[] = [];
  const neutralLines: string[] = [];
  let active: 'none' | 'ru' | 'en' = 'none';
  let sawMarker = false;

  for (const line of lines) {
    const trimmed = line.trim();
    if (RU_MARKER_RE.test(trimmed) || BRACKET_RU_RE.test(trimmed)) {
      active = 'ru';
      sawMarker = true;
      continue;
    }
    if (EN_MARKER_RE.test(trimmed) || BRACKET_EN_RE.test(trimmed)) {
      active = 'en';
      sawMarker = true;
      continue;
    }
    if (/^---+$/.test(trimmed) && sawMarker) {
      continue;
    }
    if (active === 'ru') {
      ruLines.push(line);
    } else if (active === 'en') {
      enLines.push(line);
    } else {
      neutralLines.push(line);
    }
  }

  const ru = ruLines.join('\n').trim();
  const en = enLines.join('\n').trim();
  const neutral = neutralLines.join('\n').trim();
  return {
    ru,
    en,
    neutral,
    hasRu: ru.length > 0,
    hasEn: en.length > 0,
  };
}

export function parseMarkdownBlocks(section: string): ChangelogBlock[] {
  const blocks: ChangelogBlock[] = [];
  const lines = section.split(/\r?\n/);

  for (const rawLine of lines) {
    const line = rawLine.trim();
    if (!line || /^---+$/.test(line)) continue;

    const h3 = line.match(/^###\s+(.+)$/);
    if (h3) {
      blocks.push({ kind: 'category', title: h3[1].replace(/\*\*/g, '').trim() });
      continue;
    }
    const h2 = line.match(/^##\s+(.+)$/);
    if (h2) {
      blocks.push({ kind: 'heading', level: 2, spans: parseInlineSpans(h2[1].trim()) });
      continue;
    }
    const h1 = line.match(/^#\s+(.+)$/);
    if (h1) {
      blocks.push({ kind: 'heading', level: 1, spans: parseInlineSpans(h1[1].trim()) });
      continue;
    }

    // Standalone bold line like **Моя волна** -> category header
    const boldCat = line.match(/^\*\*([^*]{2,60})\*\*:?$/);
    if (boldCat) {
      blocks.push({ kind: 'category', title: boldCat[1].trim() });
      continue;
    }

    const bullet = line.match(/^(?:[-*•]|\d+\.)\s+(.+)$/);
    if (bullet) {
      blocks.push({ kind: 'item', spans: parseInlineSpans(bullet[1].trim()) });
      continue;
    }

    // Legacy plain-text line (e.g. latest.json v0.1.21 or v0.1.20):
    // treat as item unless it's a short greeting/closing line
    if (blocks.length === 0 && /^Flowly\s+v\d/i.test(line)) {
      blocks.push({ kind: 'heading', level: 2, spans: parseInlineSpans(line) });
    } else if (/^(?:Спасибо|Thank you)/i.test(line)) {
      blocks.push({ kind: 'paragraph', spans: parseInlineSpans(line) });
    } else {
      blocks.push({ kind: 'item', spans: parseInlineSpans(line) });
    }
  }

  return blocks;
}

export function parseChangelogForLang(
  raw: string,
  requestedLang: ChangelogLang,
  fallbackLines: string[] = []
): ParsedChangelog {
  const trimmed = raw.trim();
  if (!trimmed) {
    return {
      blocks: fallbackLines.map((l) => ({ kind: 'item', spans: parseInlineSpans(l) })),
      hasRu: requestedLang === 'ru',
      hasEn: requestedLang === 'en',
      isBilingual: false,
      missingRequestedLang: false,
      resolvedLang: requestedLang,
    };
  }

  const split = splitBilingualChangelog(trimmed);
  const isBilingual = split.hasRu && split.hasEn;

  let chosenText = '';
  let resolvedLang: ChangelogLang = requestedLang;
  let missingRequestedLang = false;

  if (split.hasRu || split.hasEn) {
    if (requestedLang === 'ru') {
      if (split.hasRu) {
        chosenText = split.ru;
      } else {
        chosenText = split.en;
        resolvedLang = 'en';
        missingRequestedLang = true;
      }
    } else {
      if (split.hasEn) {
        chosenText = split.en;
      } else {
        chosenText = split.ru;
        resolvedLang = 'ru';
        missingRequestedLang = true;
      }
    }
    // Prepend neutral header lines if any (e.g. "# Flowly v0.1.21") before the language sections
    if (split.neutral && !/^#\s+Flowly/i.test(chosenText)) {
      const neutralHeading = split.neutral
        .split(/\r?\n/)
        .filter((l) => /^#\s+/.test(l.trim()))
        .join('\n');
      if (neutralHeading) {
        chosenText = `${neutralHeading}\n${chosenText}`;
      }
    }
  } else {
    // Legacy single-language or plain-text changelog
    chosenText = split.neutral || trimmed;
    const looksRussian = /[а-яА-ЯёЁ]/.test(chosenText);
    const looksEnglish = /[a-zA-Z]{3,}/.test(chosenText) && !looksRussian;
    if (requestedLang === 'en' && looksRussian) {
      missingRequestedLang = true;
      resolvedLang = 'ru';
    } else if (requestedLang === 'ru' && looksEnglish) {
      missingRequestedLang = true;
      resolvedLang = 'en';
    }
  }

  const blocks = parseMarkdownBlocks(chosenText);
  return {
    blocks:
      blocks.length > 0
        ? blocks
        : fallbackLines.map((l) => ({ kind: 'item', spans: parseInlineSpans(l) })),
    hasRu: split.hasRu,
    hasEn: split.hasEn,
    isBilingual,
    missingRequestedLang,
    resolvedLang,
  };
}
