# Palantarr Quality

Quality profiles, and releases judged under them, for every manager: Movies,
TV and Games ask it which release to fetch and whether what they have is
good enough.

## What it provides

- **`release.score`** (a `ReleaseScoreRequest`): each release accepted or
  refused, with a score and why, under the profile asked for or the media
  type's default; and whether the quality on hand (`have`) meets the
  cutoff. A quality not known (none, or a name that says none) isn't
  known to be below it, so a manager doesn't fetch that file again on its
  own. A release no better than what's on hand is refused; at the
  same quality, one whose custom formats score more is better, while
  what's on hand (`have_release`) scores below the profile's
  upgrade-until. A PROPER (by any group) or a REPACK (by the group on
  hand, where both are named) of the quality on hand is better than a
  release on hand that's neither; when that release isn't known, it
  isn't.

A release's quality is what its name says (resolution and source, such as
`WEB-DL 1080p`); a name without a resolution takes it from the release's
`video_height`, and a release of no known source is allowed by its
resolution. A file here already is judged by its `file_quality`, as its
manager read it, instead. Its score is that quality's rank, then: meeting the cutoff,
a season pack when several of its episodes are wanted, a proper or repack,
a preferred codec, each preferred word (the first the most), seeders, and
each custom format its name matches, by the profile's score for it. The
rules are a corpus, `tests/cases.json`.

## Configuration

| Setting | Environment | Default | Description |
| --- | --- | --- | --- |
| `profiles` | `PALANTARR_QUALITY_PROFILES` |  | What may be fetched and what's enough; none, the built-in HD, Ultra HD, Games and Any. `allowed`: any of, with commas between: `DVD`, `HDTV`, `WEBRip`, `WEB-DL`, `Bluray`, `Remux`, `480p`, `DVD 480p`, `HDTV 480p`, `WEBRip 480p`, `WEB-DL 480p`, `Bluray 480p`, `Remux 480p`, `720p`, `HDTV 720p`, `WEBRip 720p`, `WEB-DL 720p`, `Bluray 720p`, `Remux 720p`, `1080p`, `HDTV 1080p`, `WEBRip 1080p`, `WEB-DL 1080p`, `Bluray 1080p`, `Remux 1080p`, `2160p`, `HDTV 2160p`, `WEBRip 2160p`, `WEB-DL 2160p`, `Bluray 2160p`, `Remux 2160p`. `cutoff`: one of `DVD`, `HDTV`, `WEBRip`, `WEB-DL`, `Bluray`, `Remux`, `480p`, `DVD 480p`, `HDTV 480p`, `WEBRip 480p`, `WEB-DL 480p`, `Bluray 480p`, `Remux 480p`, `720p`, `HDTV 720p`, `WEBRip 720p`, `WEB-DL 720p`, `Bluray 720p`, `Remux 720p`, `1080p`, `HDTV 1080p`, `WEBRip 1080p`, `WEB-DL 1080p`, `Bluray 1080p`, `Remux 1080p`, `2160p`, `HDTV 2160p`, `WEBRip 2160p`, `WEB-DL 2160p`, `Bluray 2160p`, `Remux 2160p`. `preferredCodecs`: any of, with commas between: `AV1`, `HEVC` (HEVC / H.265), `H264` (H.264 / AVC), `XviD` (XviD / DivX). `languages`: any of, with commas between: `English`, `French`, `German`, `Spanish`, `Italian`, `Dutch`, `Portuguese`, `Russian`, `Polish`, `Swedish`, `Norwegian`, `Danish`, `Finnish`, `Japanese`, `Korean`, `Chinese`, `Hindi`. `preferredProtocol`: one of `usenet`, `torrent`. |
| `customFormats` | `PALANTARR_QUALITY_CUSTOM_FORMATS` |  | Named sets of terms a release's name is matched against; each profile scores them. |
| `rejectWords` | `PALANTARR_QUALITY_REJECT_WORDS` |  | Comma-separated terms that refuse a release under any profile. |
| `requiredWords` | `PALANTARR_QUALITY_REQUIRED_WORDS` |  | Comma-separated terms a release must have one of under any profile, beside its own. |
| `formatScores` | `PALANTARR_QUALITY_FORMAT_SCORES` |  | Comma-separated format=score, for each profile that doesn't score that format itself. |

A profile: `id`, `name`, `mediaTypes`, `allowed` qualities (none, any),
`cutoff`, `minScore`, `minSeeders` (torrents), `preferredCodecs`,
`preferredWords`, `rejectWords`, `requiredWords`, `languages`,
`delayMinutes`, `usenetDelayMinutes`, `torrentDelayMinutes`,
`preferredProtocol`, `preferWhole` (season packs), `formatScores`,
`minFormatScore` and `upgradeUntilFormatScore`.

A quality or a language that isn't one of those listed is refused. A term
no name can match (a field's value there isn't, a field there isn't, no
pattern), or a score for a custom format there isn't, is left out of the
judging: the **Settings known** check in the Doctor, and **Test**
on a profile or a format, say which, and what is known.

A profile's release terms: a release with any of its `rejectWords` is
refused, and so is one with none of its `requiredWords` (when it lists
any). The global `rejectWords` and `requiredWords` are judged the same
under every profile, beside its own; the global `formatScores` score
each format a profile doesn't score itself.

`languages` lists those wanted (`French,English`); a release whose name
tags only others is refused. One tagging none is taken as in a wanted
language, and `Multi` (several, unnamed) as including one. A language
counts after the name's year, episode or quality, so a title's word
(`The French Dispatch`) isn't one.

`delayMinutes` holds a release until that long after it was published
(its `publish_date`), so a better one found meanwhile wins the next
search; one of no known date isn't held. `usenetDelayMinutes` (an `.nzb`)
and `torrentDelayMinutes` (a torrent or magnet), when set, are those
protocols' delays instead. A release by the `preferredProtocol` (`usenet`
or `torrent`) scores 25 more, as much as a proper.

### Terms

Words, custom formats and the rest match a release's name by terms,
separated by commas:

- a word or phrase, on whole words (`ts` isn't in `cuts`);
- a pattern between slashes, any case (`/HDR(10)?/`);
- a field of the name and its value: `resolution:2160p`, `source:Remux`,
  `quality:WEB-DL 1080p`, `codec:HEVC` (`x265` reads the same),
  `group:GRP` (after the name's last hyphen, or in brackets in front) or
  `language:French`.

### Custom formats

A custom format is a `name`, its `terms` (any one; with `matchAll`, every
one) and `exclude` terms (none of them). A profile scores the formats it
names in `formatScores` (`HDR=50, Bad group=-1000`); a release's format
score is the sum of those its name matches, added to its score.

- `minFormatScore`: a release scoring less is refused.
- `upgradeUntilFormatScore`: at the quality on hand, a release scoring more
  than the release on hand is an upgrade until that one scores this; what's
  on hand meets the cutoff only once it does. Unset, only a better quality
  is an upgrade. The release on hand is the one its file came from, as the
  manager recorded it; when that isn't known, the quality alone decides.
