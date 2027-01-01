// The reader's own helpers (ui/book.js): a CBZ's pages, an EPUB's paths and
// spine, image types, reading direction and spreads.
import test from 'node:test';
import assert from 'node:assert/strict';
import {
  comicPageEntries,
  defaultReadingDirection,
  firstReached,
  imageMimeType,
  parseContainerOpfPath,
  parseEpubSpine,
  readingUnits,
  resolveZipPath,
  shouldDefaultTwoPage,
  spreadIndices,
} from '../ui/book.js';

test('comic pages are the images, naturally ordered, without folders or macOS forks', () => {
  const entries = ['page10.jpg', 'page2.jpg', '__MACOSX/._page2.jpg', 'ComicInfo.xml', 'extras/', 'cover.PNG']
    .map((name) => ({ name }));
  assert.deepEqual(comicPageEntries(entries).map((p) => p.name), ['cover.PNG', 'page2.jpg', 'page10.jpg']);
  assert.deepEqual(comicPageEntries(null), []);
});

test('EPUB container and OPF spine parsing resolve chapter order relative to OPF directory', () => {
  const container = '<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>';
  const opfPath = parseContainerOpfPath(container);
  assert.equal(opfPath, 'OEBPS/content.opf');
  const opf = `
    <package>
      <manifest>
        <item id="ch1" href="text/ch1.xhtml"/>
        <item id="ch2" href="text/ch2.xhtml"/>
      </manifest>
      <spine>
        <itemref idref="ch2"/>
        <itemref idref="ch1"/>
      </spine>
    </package>`;
  assert.deepEqual(parseEpubSpine(opf, opfPath), ['OEBPS/text/ch2.xhtml', 'OEBPS/text/ch1.xhtml']);
});

test('resolveZipPath resolves relative EPUB image hrefs and ignores external URIs', () => {
  assert.equal(resolveZipPath('OEBPS/text/ch1.xhtml', '../images/cover.jpg'), 'OEBPS/images/cover.jpg');
  assert.equal(resolveZipPath('OEBPS/wrap0000.html', 'cover%20page.png#top'), 'OEBPS/cover page.png');
  assert.equal(resolveZipPath('ch1.html', 'img/p1.jpeg'), 'img/p1.jpeg');
  assert.equal(resolveZipPath('OEBPS/ch1.html', 'https://example.com/x.png'), null);
  assert.equal(imageMimeType('OEBPS/cover.jpg'), 'image/jpeg');
  assert.equal(imageMimeType('OEBPS/cover.svg'), 'image/svg+xml');
});

test("defaultReadingDirection reads the item's reading_direction field, and defaults manga to rtl", () => {
  assert.equal(defaultReadingDirection({ fields: { reading_direction: 'RTL' } }, 'comic'), 'rtl');
  assert.equal(defaultReadingDirection({ fields: { reading_direction: 'ltr' } }, 'manga'), 'ltr');
  assert.equal(defaultReadingDirection({ reading_direction: 'rtl' }, 'comic'), 'ltr', 'only the fields say it');
  assert.equal(defaultReadingDirection({ fields: { reading_direction: 'sideways' } }, 'comic'), 'ltr');
  assert.equal(defaultReadingDirection(null, 'comic'), 'ltr');
  assert.equal(defaultReadingDirection({}, 'manga'), 'rtl');
  assert.equal(defaultReadingDirection({ media_type: 'manga' }, null), 'rtl');
  assert.equal(defaultReadingDirection({}, 'comic'), 'ltr');
  assert.equal(shouldDefaultTwoPage(1600, 750), true);
  assert.equal(shouldDefaultTwoPage(1400, 750), false);
  assert.deepEqual(spreadIndices(0, 4, true), [0, 1]);
  assert.deepEqual(spreadIndices(3, 4, true), [3]);
  assert.deepEqual(spreadIndices(1, 4, false), [1]);
});

test('a place in a chapter is counted by what is read, not how it is spaced or laid out', () => {
  const units = readingUnits(['\n  ', 'It was  night.', null, ' The end']);
  assert.equal(units.count, 11 + 1 + 6);
  assert.deepEqual(units.at(0), { part: 1, offset: 0 });
  assert.deepEqual(units.at(5), { part: 1, offset: 8 });
  assert.deepEqual(units.at(11), { part: 2, offset: 0 });
  assert.deepEqual(units.at(12), { part: 3, offset: 1 });
  assert.equal(units.at(18), null);
  assert.equal(readingUnits(['It was', ' night. ', null, 'The\nend']).count, units.count);
  assert.equal(readingUnits([]).count, 0);
});

test('the first thing on a page is found among all there are', () => {
  for (const count of [0, 1, 7, 100]) {
    for (let first = 0; first <= count; first += 1) assert.equal(firstReached(count, (n) => n >= first), first);
  }
});
