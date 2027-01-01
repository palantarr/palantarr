// Requests' backend, stood in for: made-up requests, reports and removals,
// so a test may decide on them without a word to anyone's downloads.
import { fakeApp } from '@palantarr/e2e';

/** A request for a zine by someone else, waiting; `fields` over it. */
export const aRequest = (fields = {}) => ({
  key: 'k1', plugin: 'e2e-shelf', media_type: 'e2e-zine', item_id: '1', title: 'Lantern Hours',
  status: 'waiting', owner: 'una@example.com', owner_name: 'Una', created_at: '2026-12-01T00:00:00Z', ...fields,
});

/** The backend for someone who may approve (or not), holding `mine`, and
 *  `all` for an approver; `answers` as `fakeApp`'s, over it. What was
 *  written. */
export function fakeRequests(page, { approver = true, mine = [], all = mine, problems = [], removals = [], ...answers } = {}) {
  return fakeApp(page, 'palantarr-requests', {
    mine: () => ({ requests: mine, can_approve: approver, failures: [] }),
    all: () => ({ requests: all, failures: [] }),
    problems: () => ({ problems }),
    removals: () => ({ removals }),
    follows: { follows: [], tags: [] },
    config: { version: 3, config: { auto_approve_rules: [], quotas: [], routing_rules: [] } },
    takers: { 'e2e-shelf': { name: 'Shelf', media_types: ['e2e-zine'] } },
    ...answers,
  });
}
