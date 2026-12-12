import { describe, expect, it } from 'vitest';
import { genreMapText, parseGenreMap, parseGenres } from './RepairStyle';

describe('style guide text', () => {
  it('reads genre mappings in any arrow form', () => {
    expect(
      parseGenreMap('hip hop → Hip-Hop\n\nrnb -> R&B\nelectronica = Electronic\nnonsense'),
    ).toEqual({
      'hip hop': 'Hip-Hop',
      rnb: 'R&B',
      electronica: 'Electronic',
    });
  });
  it('round-trips the mapping', () => {
    const m = { 'hip hop': 'Hip-Hop', rnb: 'R&B' };
    expect(parseGenreMap(genreMapText(m))).toEqual(m);
  });
  it('splits genres by line or comma, without blanks or repeats', () => {
    expect(parseGenres('Rock, Jazz\n\nRock\n Electronic ')).toEqual(['Rock', 'Jazz', 'Electronic']);
  });
});
