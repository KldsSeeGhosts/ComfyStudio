import { describe, expect, it } from 'vitest';
import { adjustTagWeight, formatCount, insertTag, parseTagCsv, searchTags, tokenAt, usedTags } from './tags';

const csv = [
  'tag,category,count,alias',
  'hair_ornament,0,500,',
  'long_hair,0,3600,"ロングヘア,long hair,longhair"',
  '1girl,0,4900,"女の子,girl"',
  'hatsune_miku,4,75,"初音ミク,miku"',
  'miku_(vocaloid),4,20,',
  'longing,0,10,',
  'very_long_hair,0,900,',
  '^_^,0,300,',
  'tag,0,978,',
  '"don\'t_say_""lazy""",0,616,"Don\'t_say_“lazy”"',
].join('\r\n');
const tags = parseTagCsv(csv);
const names = (query: string) => searchTags(tags, query).map(item => item.tag.name);

describe('tag data', () => {
  it('reads quoted alias lists and orders by post count', () => {
    expect(tags.map(tag => tag.name).slice(0, 2)).toEqual(['1girl', 'long_hair']);
    // A tag can be literally named "tag" and can contain quotes; only the header row is skipped.
    expect(tags.map(tag => tag.name)).toEqual(expect.arrayContaining(['tag', 'don\'t_say_"lazy"']));
    expect(tags).toHaveLength(10);
    expect(tags.find(tag => tag.name === 'long_hair')?.aliases).toEqual(['ロングヘア', 'long hair', 'longhair']);
    expect(tags.find(tag => tag.name === 'hatsune_miku')?.category).toBe(4);
  });
});

describe('tag search', () => {
  it('ranks prefixes, then word starts, then aliases, then substrings', () => {
    expect(names('long')).toEqual(['long_hair', 'longing', 'very_long_hair']);
    expect(names('hair')).toEqual(['hair_ornament', 'long_hair', 'very_long_hair']);
    expect(names('girl')).toEqual(['1girl']);
    expect(searchTags(tags, 'girl')[0]).toMatchObject({ alias: 'girl', start: 0, length: 4 });
    expect(searchTags(tags, 'miku').map(item => [item.tag.name, item.start])).toEqual([['miku_(vocaloid)', 0], ['hatsune_miku', 8]]);
  });
  it('matches aliases and says which one matched', () => {
    const [match] = searchTags(tags, 'ロング');
    expect(match).toMatchObject({ tag: { name: 'long_hair' }, alias: 'ロングヘア', start: 0 });
  });
  it('treats spaces and underscores alike and ignores escapes', () => {
    expect(names('long h')).toEqual(['long_hair', 'very_long_hair']);
    expect(names('very_long')).toEqual(['very_long_hair']);
    expect(names('miku \\(voca')).toEqual(['miku_(vocaloid)']);
  });
  it('waits for two characters and treats a trailing space as a finished word', () => {
    expect(names('l')).toEqual([]);
    expect(names('long ')).toEqual(['long_hair', 'very_long_hair']);
  });
  it('flags tags that are already in the prompt', () => {
    const used = usedTags('(long hair:1.2), miku \\(vocaloid\\)\n1girl');
    expect([...used].sort()).toEqual(['1girl', 'long_hair', 'miku_(vocaloid)']);
    const flags = searchTags(tags, 'hair', 8, used).map(item => [item.tag.name, item.used]);
    expect(flags).toEqual([['hair_ornament', false], ['long_hair', true], ['very_long_hair', false]]);
  });
});

describe('the tag being typed', () => {
  it('spans the comma separated tag around the caret', () => {
    const text = '1girl, long ha, solo';
    expect(tokenAt(text, 14)).toEqual({ start: 7, end: 14, query: 'long ha' });
    expect(tokenAt('1girl, ', 7)).toBeNull();
    expect(tokenAt('', 0)).toBeNull();
  });
  it('stops at weight syntax but keeps escaped parentheses in the name', () => {
    expect(tokenAt('(blue ha:1.2), x', 8)).toEqual({ start: 1, end: 8, query: 'blue ha' });
    expect(tokenAt('(blue ha:1.2), x', 8)?.end).toBe(8);
    expect(tokenAt('miku \\(voc', 10)).toEqual({ start: 0, end: 10, query: 'miku \\(voc' });
  });
  it('leaves lora and embedding syntax alone', () => {
    expect(tokenAt('<lora:style', 11)).toBeNull();
    expect(tokenAt('1girl, <lora:style', 18)).toBeNull();
  });
});

describe('inserting a tag', () => {
  const insert = (text: string, caret: number, name: string, style: 'spaces' | 'underscores' = 'spaces') => {
    const result = insertTag(text, tokenAt(text, caret)!, name, style);
    return `${result.text.slice(0, result.caret)}|${result.text.slice(result.caret)}`;
  };
  it('adds a comma at the end and moves past an existing one', () => {
    expect(insert('1girl, long ha', 14, 'long_hair')).toBe('1girl, long hair, |');
    expect(insert('1girl, long ha, solo', 14, 'long_hair')).toBe('1girl, long hair, |solo');
    expect(insert('long ha\nsecond line', 7, 'long_hair')).toBe('long hair,|\nsecond line');
  });
  it('replaces the whole word the caret is inside and keeps weights', () => {
    expect(insert('(long ha:1.2)', 8, 'long_hair')).toBe('(long hair|:1.2)');
    expect(insert('lon_hair, x', 3, 'long_hair')).toBe('long hair, |x');
  });
  it('keeps text after the caret and separates the completed tag from the next phrase', () => {
    expect(insert('long ha blue sky, solo', 7, 'long_hair')).toBe('long hair, |blue sky, solo');
    expect(insert('long ha   blue sky', 7, 'long_hair')).toBe('long hair, |blue sky');
    expect(insert('long ha, blue sky', 7, 'long_hair')).toBe('long hair, |blue sky');
  });
  it('escapes parentheses and honors the underscore style', () => {
    expect(insert('miku', 4, 'miku_(vocaloid)')).toBe('miku \\(vocaloid\\), |');
    expect(insert('lon', 3, 'long_hair', 'underscores')).toBe('long_hair, |');
  });
  it('keeps emoticon underscores', () => {
    expect(insert('^_', 2, '^_^')).toBe('^_^, |');
  });
});

describe('selected prompt weights', () => {
  it('wraps selected text and keeps it selected for repeated increases and decreases', () => {
    const first = adjustTagWeight('1girl, blue hair, solo', 7, 16, 0.1)!;
    expect(first).toEqual({ text: '1girl, (blue hair:1.1), solo', start: 7, end: 22 });
    const next = adjustTagWeight(first.text, first.start, first.end, 0.1)!;
    expect(next.text).toBe('1girl, (blue hair:1.2), solo');
    expect(adjustTagWeight(next.text, next.start, next.end, -0.1)?.text).toBe(first.text);
    expect(adjustTagWeight('blue hair', 0, 9, -0.1)?.text).toBe('(blue hair:0.9)');
    expect(adjustTagWeight(first.text, first.start, first.end, -0.1))
      .toEqual({ text: '1girl, blue hair, solo', start: 7, end: 16 });
    expect(adjustTagWeight('(blue hair:0.9)', 0, 15, 0.1))
      .toEqual({ text: 'blue hair', start: 0, end: 9 });
    expect(adjustTagWeight('(blue hair:1.1)', 1, 10, -0.1))
      .toEqual({ text: 'blue hair', start: 0, end: 9 });
  });
  it('updates an existing weight when only the phrase inside is selected', () => {
    expect(adjustTagWeight('(blue hair:1.2), solo', 1, 10, 0.1))
      .toEqual({ text: '(blue hair:1.3), solo', start: 0, end: 15 });
    expect(adjustTagWeight('(blue hair)', 0, 11, 0.1)?.text).toBe('(blue hair:1.2)');
    expect(adjustTagWeight('blue hair', 4, 4, 0.1)).toBeNull();
  });
});

describe('counts', () => {
  it('abbreviates post counts', () => {
    expect([4974288, 651387, 12345, 1234, 834].map(formatCount)).toEqual(['5.0M', '651k', '12k', '1.2k', '834']);
  });
});
