//! What Games declares: its media type and fields (its platforms the
//! configured ones), its dataset, reports, jobs, and why it needs what it
//! does; the rest is every manager's ([`palantarr_manager::manifest`]).

use palantarr_manager::{Declared, Needs, bar_report, status_field};
use palantarr_sdk::{Field, FieldKind, FieldOption, FrontendViewRef, Manifest, PremadeFrontend};

use crate::{Games, GamesConfig, ID};

const GAME_ICON: &str = "data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'><rect x='2' y='6' width='20' height='12' rx='4'/><path d='M6 12h4M8 10v4'/><circle cx='15.5' cy='10.5' r='1' fill='currentColor'/><circle cx='17.5' cy='13.5' r='1' fill='currentColor'/></svg>";

impl Games {
    pub fn manifest_for(cfg: &GamesConfig) -> Manifest {
        let extensions = cfg.own.extensions();
        let extensions: Vec<&str> = extensions.iter().map(String::as_str).collect();
        let manifest = palantarr_manager::manifest::<Self>(Declared {
            name: "Palantarr Games",
            version: env!("CARGO_PKG_VERSION"),
            media: ("Games", GAME_ICON, game_fields(cfg)),
            browse_by: Field::platform(),
            indexed: &["status", "release_date"],
            summary: ("Games library", 35),
            ui: "games.js",
            dataset: (
                "Games",
                "Owned, wanted, and downloading games with platform, hash, and file size metadata.",
                dataset_fields(),
            ),
            reports: vec![bar_report(
                ID,
                "games",
                ("games-by-platform", "Games by platform", "Game counts grouped by configured platform."),
                "platform",
            )],
            docs: (
                "Games",
                "Games keeps your game collection by platform and fetches the ones you want.",
                "Configure platforms, library paths, DAT verification, and automated imports.",
            ),
            needs: Needs {
                catalogue: (
                    true,
                    "Search game metadata catalogues",
                    "Resolve full game metadata when requesting or viewing a title",
                ),
                indexers: "Search configured indexers for wanted and cutoff-unmet games",
                submit: "Hand off matched game releases to a download client",
                assist: None,
                art: Some("Write a game's box art in its system's images folder when it's imported"),
            },
            extensions: &extensions,
            jobs: (
                (
                    "Scan game library",
                    "Scan configured platform folders, verify hashes against DAT files, and import completed downloads.",
                ),
                "Take the indexers' latest releases and grab those wanted games take.",
                (
                    "Search wanted games",
                    "Search indexers for monitored wanted and cutoff-unmet games and grab the release preferred.",
                ),
            ),
        });
        Manifest { frontends: vec![play()], ..manifest }
    }
}

/// The ready-made frontend of games alone, for a handheld or a pad.
fn play() -> PremadeFrontend {
    PremadeFrontend {
        id: "play".into(),
        name: "Play".into(),
        description: Some("Games and nothing else, in large type, for a handheld or a controller.".into()),
        default_slug: "play".into(),
        views: vec![FrontendViewRef { plugin: "library".into(), view: "library".into() }],
        allow_search: true,
        hide_sidebar: true,
        large: true,
        media_types: vec!["game".into()],
        ..Default::default()
    }
}

/// A game's platform, one of `cfg`'s.
pub(crate) fn platform_field(cfg: &GamesConfig) -> Field {
    let options = cfg.own.platforms.iter().map(|p| {
        let opt = FieldOption::new(&p.id).label(&p.name);
        match p.valid_icon() {
            Some(icon) => opt.icon(icon),
            None => opt,
        }
    });
    Field::platform().with_options(options.collect())
}

/// A game's fields, its platform one of `cfg`'s.
fn game_fields(cfg: &GamesConfig) -> Vec<Field> {
    vec![
        platform_field(cfg),
        status_field(),
        Field::year(),
        Field::genre(),
        // The catalogue's tags, kept when it's looked up.
        Field::studio(),
        Field::publisher(),
        Field::collection(),
        Field::new("crc32", "CRC-32", FieldKind::Text).unfiltered().unsorted().ungrouped(),
        Field::new("sha1", "SHA-1", FieldKind::Text).unfiltered().unsorted().ungrouped(),
        Field::new("file_path", "File path", FieldKind::Text).unfiltered().unsorted().ungrouped(),
        Field::size().unfiltered(),
    ]
}

/// The `games` dataset's fields.
fn dataset_fields() -> Vec<Field> {
    vec![
        Field::new("id", "ID", FieldKind::Text).unfiltered().unsorted().ungrouped(),
        Field::new("title", "Title", FieldKind::Text).unfiltered().ungrouped(),
        Field::platform(),
        Field::status(),
        Field::year().ungrouped(),
        Field::size().unfiltered(),
        Field::new("crc32", "CRC-32", FieldKind::Text).unfiltered().unsorted().ungrouped(),
        Field::new("sha1", "SHA-1", FieldKind::Text).unfiltered().unsorted().ungrouped(),
        Field::new("file_path", "File path", FieldKind::Text).unfiltered().unsorted().ungrouped(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_is_valid_and_populates_platform_field_options_with_icons() {
        let cfg = GamesConfig::default();
        let m = Games::manifest_for(&cfg);
        assert!(m.problems().is_empty(), "manifest problems: {:?}", m.problems());
        assert_eq!(m.name, "Palantarr Games");
        let game = m.media_types.iter().find(|t| t.id == "game").expect("game media type");
        let platform = game.fields.iter().find(|f| f.id == "platform").expect("platform field");
        assert!(!platform.options.is_empty());
        assert_eq!(Field { options: vec![], ..platform.clone() }, Field::platform(), "the shared field");
        assert_eq!(game.browse_by.as_deref(), Some("platform"));
        assert!(platform.options.iter().all(|o| o.icon.as_deref().is_some_and(|i| i.starts_with("data:image/"))));
        let identify = m.offers.iter().find(|o| o.capability == "identify").expect("an identify offer");
        let hints = m.needs.iter().find(|n| n.capability == "identify.hints").expect("asked of what it scans");
        assert!(!hints.required, "{hints:?}");
        let play = &m.frontends[0];
        assert!(play.large && play.media_types == ["game"], "{play:?}");
        assert!(["sfc", "gba", "zip", "iso"].iter().all(|t| identify.tags.iter().any(|g| g == t)), "{identify:?}");
    }
}
