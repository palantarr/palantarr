// The listing's pictures: a public-domain manga and made-up ones, as its
// GraphQL lists them.
import { drawn, listing, works } from '@palantarr/e2e/listing';

const manga = [
  ...works('manga'),
  { title: 'The Tide Clerk', by: 'Ren Asagiri', genres: ['Fantasy'] },
  { title: 'Second Platform', by: 'Mio Tazawa', genres: ['Drama'] },
  { title: 'Kiln Street', by: 'Haru Oda', genres: ['Comedy'] },
].map((work, i) => ({ ...work, id: i + 1, art: work.cover || drawn(work.title, work.by) }));
const nodes = manga.map(({ id, title, by, genres }) => ({
  id, title, author: by, artist: by, genre: genres, status: 'ONGOING', thumbnailUrl: 'cover', inLibrary: true,
  unreadCount: 2 * id, downloadCount: 10 * id, chapters: { totalCount: 12 * id },
}));
const chapters = nodes.map(({ id, title, genre, chapters: { totalCount } }) => ({
  id, name: `Chapter ${totalCount}`, chapterNumber: totalCount, uploadDate: `${Date.now() - id * 864e5}`, isDownloaded: id % 2 === 1,
  manga: { id, title, genre, thumbnailUrl: 'cover' },
}));

listing('suwayomi-integration', {
  settings: (upstream) => ({ url: upstream }),
  answers: {
    'POST /api/graphql': ({ body }) => {
      const { query, variables } = JSON.parse(body);
      if (/chapters\s*\(/.test(query)) return { data: { chapters: { nodes: chapters } } };
      if (/manga\s*\(/.test(query)) return { data: { manga: nodes[variables.id - 1] } };
      return { data: { mangas: { nodes }, aboutServer: { version: 'made-up' } } };
    },
    like: [[/\/manga\/(\d+)\/thumbnail/, ({ match }) => manga[match[1] - 1].art]],
  },
}, async ({ library, widget }) => {
  await library('manga', manga.map((m) => m.title), 'suwayomi-integration-library');
  await widget('Recent chapters (Suwayomi)', [manga[1].title], 'suwayomi-integration-recent-widget');
});
