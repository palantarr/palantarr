// The listing's picture: made-up files on a web server's own pages.
import { listing } from '@palantarr/e2e/listing';

const FILES = [
  ['field-recordings-vol-1.zip', '412M'], ['harbour-radio-hour-041.mp3', '58M'], ['harbour-radio-hour-042.mp3', '61M'],
  ['lantern-weekly-2026-11.pdf', '9.3M'], ['lantern-weekly-2026-12.pdf', '8.8M'], ['old-town-survey-maps.zip', '1.2G'],
];
const page = `<html><head><title>Index of /files/</title></head><body><h1>Index of /files/</h1><hr><pre><a href="../">../</a>
${FILES.map(([name, size], i) => `<a href="${name}">${name}</a>  1${i}-Dec-2026 09:12  ${size}`).join('\n')}
</pre><hr></body></html>`;

listing('palantarr-http-directory', {
  needs: ['download.submit'],
  settings: (upstream) => ({ sources: [{ name: 'Village archive', url: `${upstream}/files/`, media_type: 'file', label: 'Files', library: true }] }),
  answers: { 'GET /files/': { headers: { 'content-type': 'text/html' }, body: page } },
}, async ({ library }) => {
  await library('file', ['harbour-radio-hour-041'], 'palantarr-http-directory-library');
});
