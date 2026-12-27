/** Something the user can do, whatever it is started with. */
export interface Action {
  /** Stable, unlike the title. */
  id: string;
  title: string;
  /** Other words that find it, for example the title in another language. */
  aliases: string[];
  run: () => void;
}

/** For comparing: without case and accents, and with one `i`, because Turkish has two. */
export function fold(text: string): string {
  return text
    .toLocaleLowerCase("tr")
    .normalize("NFD")
    .replace(/\p{Mark}/gu, "")
    .replaceAll("ı", "i");
}

/** Those that contain every word of the query. Where a word starts a word of the title comes first. */
export function search(actions: Action[], query: string): Action[] {
  const words = fold(query).split(/\s+/).filter(Boolean);
  const ranked = actions.flatMap((action) => {
    const names = [action.title, ...action.aliases].map(fold);
    const ranks = names.flatMap((name, index) => {
      if (!words.every((word) => name.includes(word))) return [];
      const starts = words.every((word) => ` ${name}`.includes(` ${word}`));
      return [(starts ? 0 : 2) + (index ? 1 : 0)];
    });
    return ranks.length ? [{ action, rank: Math.min(...ranks) }] : [];
  });
  return ranked.sort((a, b) => a.rank - b.rank).map(({ action }) => action);
}
