// What plugins ask an admin to approve.

/** Approves what the plugins here ask for, as an admin would: of each other,
 *  of the server, and the files they fetch. Their programs too, but where the
 *  server runs none (its `launcher`), which refuses them. */
export async function approve(page) {
  const { grants, launcher } = await (await page.request.get('/api/v1/broker/grants')).json();
  for (const { consumer, capability, approved } of grants) {
    if (approved || (!launcher && capability.startsWith('runs.'))) continue;
    const res = await page.request.put(`/api/v1/broker/grants/${consumer}/${encodeURIComponent(capability)}`, { data: { approved: true } });
    if (!res.ok()) throw new Error(`${consumer}'s ${capability}: ${await res.text()}`);
  }
}
