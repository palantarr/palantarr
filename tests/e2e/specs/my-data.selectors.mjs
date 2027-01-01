// What the specs of a user's data share.

const PARTS = [
  { id: '@settings', label: 'Settings', things: 2 },
  { id: 'probe/saves', label: 'Saved games', plugin: 'Probe', things: 1 },
];

/** Has the server say on `page` that these are the user's parts. */
export const parted = (page) => page.route(/\/api\/v1\/my-data$/, async (route) => {
  const response = await route.fetch();
  await route.fulfill({ response, json: { ...(await response.json()), parts: PARTS } });
});
