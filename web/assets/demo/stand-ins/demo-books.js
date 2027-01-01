// Demo books: a note a book.

const NOTES = '/plugins/demo-books/app/notes';

export const routes = {
  [`POST ${NOTES}/:key`]: ({ key, body }, { change }) => change(NOTES, (d) => {
    const text = String(body?.text || '').trim();
    if (text) d.notes[key] = text;
    else delete d.notes[key];
    return { key, text };
  }),
};
