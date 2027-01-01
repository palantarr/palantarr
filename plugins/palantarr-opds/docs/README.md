# Palantarr OPDS

Exposes your signed-in palantarr library (books, comics, manga, and audiobooks) as a standard **OPDS 1.2 Atom XML** catalog (`application/atom+xml;profile=opds-catalog`) so e-readers and mobile reading apps can browse, search, and download items directly while honouring palantarr permissions and content policies.

## Endpoints

All feeds are served under the plugin's routes (replace `<palantarr>` with your palantarr base URL):

| Feed | Path | Content-Type |
| --- | --- | --- |
| Root navigation catalog | `/api/v1/plugins/palantarr-opds/app/opds.xml` | `application/atom+xml;profile=opds-catalog;kind=navigation` |
| All titles (paginated) | `/api/v1/plugins/palantarr-opds/app/opds/all.xml?page=1` | `application/atom+xml;profile=opds-catalog;kind=acquisition` |
| By media type | `/api/v1/plugins/palantarr-opds/app/opds/type/{media_type}.xml?page=1` | `application/atom+xml;profile=opds-catalog;kind=acquisition` |
| Search | `/api/v1/plugins/palantarr-opds/app/opds/search.xml?q={query}` | `application/atom+xml;profile=opds-catalog;kind=acquisition` |
| OpenSearch description | `/api/v1/plugins/palantarr-opds/app/opds/opensearch.xml` | `application/opensearchdescription+xml` |

## Signing in

E-readers can't follow the browser login, so they sign in with a username and
password: list the catalog and what it links to (downloads, and the artwork of
each plugin whose items it lists) in the chart's `auth.basicAuth.paths`, and
the accounts in `auth.basicAuth.htpasswd` (see
[Users and login](../../../docs/administering/users-and-login.md#apps-that-sign-in-with-a-password)):

```yaml
auth:
  basicAuth:
    paths:
      - /api/v1/plugins/palantarr-opds/app
      - /api/v1/downloads
      - /api/v1/plugins/<plugin>/images
```

On Docker Compose, the paths go in `PALANTARR_BASIC_AUTH_PATHS`, regular
expressions with `|` between them, where one covers every plugin's artwork:

```dotenv
PALANTARR_BASIC_AUTH_PATHS=/api/v1/plugins/palantarr-opds/app|/api/v1/downloads|/api/v1/plugins/[^/]+/images
```

The accounts go in `PALANTARR_BASIC_AUTH_USERS`.

## E-reader setup

- **KOReader**: Open **Search -> OPDS catalog -> +**, enter your OPDS root URL, and your username and password.
- **Thorium Reader**: Open **Catalogs -> Add an OPDS feed**, paste the root catalog URL, and browse by media type or search.
- **Moon+ Reader**: Go to **Net Library -> Add New Catalog**, paste the root URL, and enable authentication with your username and password.
- **Panels (iOS)**: Go to **Library -> Import -> OPDS**, enter the root URL, and browse your comics and manga.

## Configuration

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `title` | `PALANTARR_OPDS_TITLE` | `palantarr OPDS` | Title shown in e-reader OPDS clients. |
| `mediaTypes` | `PALANTARR_OPDS_MEDIA_TYPES` | `book,comic,manga` | Comma-separated media types exposed in the OPDS 1.2 catalog (e.g. book,comic,manga,audiobook). |
| `pageSize` | `PALANTARR_OPDS_PAGE_SIZE` | `50` | Maximum number of items per OPDS page (10–200). |
