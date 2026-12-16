import type { DocChapterId } from '../types/theme';

export const DOC_CHAPTER_IDS: readonly DocChapterId[] = [
  'quickstart',
  'terminals',
  'agents',
  'compose',
  'ecosystem',
  'cli',
  'sdk',
  'faq',
] as const;

export function isValidDocChapter(value: string | undefined): value is DocChapterId {
  return Boolean(value && (DOC_CHAPTER_IDS as readonly string[]).includes(value));
}

export function buildDocsHash(chapter: DocChapterId, anchor?: string): string {
  if (anchor) {
    return `#docs/${chapter}/${encodeURIComponent(anchor)}`;
  }
  return `#docs/${chapter}`;
}
