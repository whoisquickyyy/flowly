const GENRE_LABELS: Record<string, string> = {
  rusrap: 'Русский рэп',
  foreignrap: 'Зарубежный рэп',
  hyperpop: 'Гиперпоп',
  hyperpopgenre: 'Гиперпоп',
  ruspop: 'Русский поп',
  rusrock: 'Русский рок',
  rusestrada: 'Эстрада',
  rusfolk: 'Русский фолк',
  phonk: 'Фонк',
  electronic: 'Электроника',
  electronics: 'Электроника',
  indie: 'Инди',
  localindie: 'Инди',
  alternative: 'Альтернатива',
  metal: 'Метал',
  hardrock: 'Хард-рок',
  rock: 'Рок',
  allrock: 'Рок',
  pop: 'Поп',
  hiphop: 'Хип-хоп',
  rap: 'Рэп',
  rnb: 'R&B',
  soul: 'Соул',
  dance: 'Танцевальная',
  house: 'Хаус',
  deephouse: 'Deep House',
  techno: 'Техно',
  trance: 'Транс',
  dubstep: 'Дабстеп',
  dnb: 'Drum & Bass',
  drumandbass: 'Drum & Bass',
  ambient: 'Эмбиент',
  lofi: 'Lo-Fi',
  chillout: 'Чиллаут',
  chill: 'Чилл',
  punk: 'Панк',
  postpunk: 'Пост-панк',
  newwave: 'New Wave',
  synthpop: 'Синти-поп',
  jazz: 'Джаз',
  blues: 'Блюз',
  classical: 'Классика',
  soundtrack: 'Саундтреки',
  films: 'Саундтреки',
  videogames: 'Игровые OST',
  folk: 'Фолк',
  shanson: 'Шансон',
  reggae: 'Регги',
  kpop: 'K-Pop',
  jpop: 'J-Pop',
  anime: 'Аниме',
  latin: 'Латина',
  estrada: 'Эстрада',
  bard: 'Авторская песня',
  spoken: 'Подкасты / Слово',
  podcasts: 'Подкасты',
};

/** Преобразует сырой slug жанра Яндекс Музыки (напр. rusrap, hyperpopgenre) в читаемое название */
export function formatGenre(raw?: string | null): string {
  if (!raw) return '';
  const trimmed = raw.trim();
  if (!trimmed) return '';
  const key = trimmed.toLowerCase().replace(/[\s_-]+/g, '');
  if (GENRE_LABELS[key]) return GENRE_LABELS[key];
  const noSuffix = key.endsWith('genre') ? key.slice(0, -5) : key;
  if (GENRE_LABELS[noSuffix]) return GENRE_LABELS[noSuffix];
  const clean = trimmed
    .replace(/genre$/i, '')
    .replace(/[-_]+/g, ' ')
    .trim();
  if (!clean) return trimmed;
  return clean.charAt(0).toUpperCase() + clean.slice(1);
}
