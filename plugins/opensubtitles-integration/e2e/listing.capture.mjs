// The listing's picture: its settings, all it has to show, with an API that
// knows no file.
import { listing } from '@palantarr/e2e/listing';

listing('opensubtitles-integration', {
  settings: (upstream) => ({ apiUrl: `${upstream}/api/v1`, apiKey: 'made-up' }),
  answers: { 'GET /api/v1/subtitles': { data: [] } },
}, async ({ settings }) => {
  await settings('OpenSubtitles', 'opensubtitles-integration-settings');
});
