// Demo games: the play log, and what was played last.

const LOG = '/plugins/demo-games/app/play-log';
const RECENT = '/fills/demo-games/recently-played';

export const routes = {
  [`POST ${LOG}`]: async ({ body }, { read, change }) => {
    const { platforms } = await read('/plugins/demo-games/app/consoles');
    const game = platforms.flatMap((p) => p.games).find((g) => g.id === body?.game_id);
    if (!game) throw new Error(`unknown game ${body?.game_id}`);
    const entry = {
      game_id: game.id,
      title: game.title,
      minutes: Math.min(1440, Math.max(1, Math.round(Number(body.minutes)) || 1)),
      note: String(body.note || '').trim().slice(0, 200),
      played_at: new Date().toISOString(),
    };
    return change(LOG, (d) => {
      d.entries = [entry, ...d.entries].slice(0, 50);
      return { entry, entries: d.entries };
    });
  },
  [`GET ${RECENT}`]: async (_, { read }) => {
    const { entries } = await read(LOG);
    if (!entries.length) return read(RECENT);
    const items = entries.slice(0, 5).map((e) => ({
      title: e.title,
      subtitle: [`${e.minutes} min`, e.note].filter(Boolean).join(' · '),
      link: '#view?plugin=demo-games&id=play-log',
    }));
    return { kind: 'list', items };
  },
};
