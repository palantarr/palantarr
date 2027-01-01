// The listing's pictures: made-up documents, as its API lists them.
import { drawn, listing } from '@palantarr/e2e/listing';

const page = (results) => ({ count: results.length, results });
const FROM = ['Hearth Heating', 'Northlight Energy', 'Wheelhouse Cover', 'Town Library', 'Mill Lane Lettings', 'Bridge Street Dental', 'Spoke & Chain'];
const named = (...names) => page(names.map((name, i) => ({ id: i + 1, name })));
const documents = [
  ['Boiler service, autumn', 1, 1, [1]], ['Electricity bill, November', 2, 2, [1, 2]], ['Car insurance renewal', 3, 3, [3]],
  ['Library card terms', 4, 3, []], ['Tenancy agreement', 5, 3, [1]], ['Dentist receipt', 6, 1, [2]],
  ['Bicycle warranty', 7, 3, [3]], ['Water meter reading', 2, 2, [1]],
].map(([title, correspondent, document_type, tags], i) => ({
  id: i + 1, title, correspondent, document_type, tags, created: `2026-${12 - i}-03`, added: `2026-12-${20 - i}T09:00:00Z`, archive_serial_number: 40 + i,
}));

listing('paperless-integration', {
  settings: (upstream) => ({ url: upstream, token: 'made-up' }),
  answers: {
    'GET /api/correspondents/': named(...FROM),
    'GET /api/document_types/': named('Receipt', 'Bill', 'Agreement'),
    'GET /api/tags/': named('Home', 'Paid', 'Vehicles'),
    'GET /api/documents/': page(documents),
    like: [[/\/documents\/(\d+)\/thumb/, ({ match }) => drawn(documents[match[1] - 1].title, FROM[documents[match[1] - 1].correspondent - 1], { paper: true })]],
  },
}, async ({ library, widget }) => {
  await library('document', documents.map((d) => d.title), 'paperless-integration-library');
  await widget('Recent documents (Paperless-ngx)', [documents[0].title], 'paperless-integration-recent-widget');
});
