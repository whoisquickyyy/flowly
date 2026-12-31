import type { LyricsWord } from './types';

export interface LyricsWordSegment {
  text: string;
  wordIdx: number;
}

export interface LyricsWordGroup {
  segments: LyricsWordSegment[];
}

/**
 * Groups `wordSynced` API segments into whole words without inserting spaces
 * between syllables of the same word, while preserving original spaces,
 * apostrophes, and punctuation.
 */
export function groupLyricsWordSegments(
  lineText: string,
  words: LyricsWord[] | undefined | null,
): LyricsWordGroup[] {
  if (!words || words.length === 0) return [];

  const groups: LyricsWordGroup[] = [];
  let current: LyricsWordSegment[] = [];
  let cursor = 0;

  for (let i = 0; i < words.length; i++) {
    const raw = words[i].text ?? '';
    const hasLeadingSpace = /^\s/.test(raw);
    const hasTrailingSpace = /\s$/.test(raw);
    const clean = raw.trim();
    if (!clean) continue;

    let spaceBeforeInLine = false;
    if (lineText && cursor < lineText.length) {
      const idx = lineText.indexOf(clean, cursor);
      if (idx !== -1) {
        if (idx > cursor && /\s/.test(lineText.slice(cursor, idx))) {
          spaceBeforeInLine = true;
        }
        cursor = idx + clean.length;
      }
    }

    if ((hasLeadingSpace || spaceBeforeInLine) && current.length > 0) {
      groups.push({ segments: current });
      current = [];
    }

    current.push({ text: clean, wordIdx: i });

    if (hasTrailingSpace && current.length > 0) {
      groups.push({ segments: current });
      current = [];
    }
  }

  if (current.length > 0) {
    groups.push({ segments: current });
  }

  return groups;
}
