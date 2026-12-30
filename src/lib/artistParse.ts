export interface ArtistToken {
  name: string;
  id?: string;
  sep: string;
}

const SEP_REGEX = /(\s*,\s*|\s+&\s+|\s+feat\.?\s+|\s+ft\.?\s+|\s+×\s+)/i;

export function parseArtistTokens(
  artistStr: string,
  artists?: { id?: string; name: string }[] | null
): ArtistToken[] {
  if (artists && artists.length > 0) {
    return artists
      .filter((a) => a.name?.trim())
      .map((a, idx) => ({
        name: a.name.trim(),
        id: a.id,
        sep: idx === 0 ? '' : ', ',
      }));
  }

  const raw = (artistStr || '').trim();
  if (!raw) return [];

  const parts = raw.split(SEP_REGEX);
  const tokens: ArtistToken[] = [];
  let pendingSep = '';

  for (let i = 0; i < parts.length; i++) {
    const part = parts[i];
    if (!part) continue;
    if (i % 2 === 1) {
      pendingSep = part;
    } else {
      const name = part.trim();
      if (name) {
        tokens.push({ name, sep: tokens.length === 0 ? '' : pendingSep || ', ' });
        pendingSep = '';
      }
    }
  }

  return tokens.length > 0 ? tokens : [{ name: raw, sep: '' }];
}
