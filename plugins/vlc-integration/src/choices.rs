//! What a user may choose as a disc plays: its sound, subtitles and
//! chapters, and its own menu.

use palantarr_sdk::{Choice, ChoiceGroup};

/// The disc's own menu, always offered: a disc begun where it was left
/// didn't start there.
const MENU: &str = "menu";

/// Each kind the player program names (`player/watch.c`), and its label.
const KINDS: [(&str, &str); 3] = [("audio", "Sound"), ("subtitle", "Subtitles"), ("chapter", "Chapters")];

/// The groups for `lines`, one for each choice: `<kind> <number> <1 for the current one>
/// <name>`. A kind with nothing to choose between isn't offered.
pub fn of(lines: &str) -> Vec<ChoiceGroup> {
    let group = |(kind, label): (&str, &str)| {
        let mut group = ChoiceGroup { label: label.into(), ..Default::default() };
        for (number, current, name) in lines.lines().filter_map(|l| option(l, kind)) {
            let id = format!("{kind}:{number}");
            if current {
                group.current = Some(id.clone());
            }
            group.options.push(Choice::new(id, named(kind, number, name)?));
        }
        (group.options.len() > 1).then_some(group)
    };
    let disc =
        ChoiceGroup { label: "Disc".into(), actions: vec![Choice::new(MENU, "The disc's menu")], ..Default::default() };
    std::iter::once(disc).chain(KINDS.into_iter().filter_map(group)).collect()
}

fn option<'a>(line: &'a str, of: &str) -> Option<(i32, bool, &'a str)> {
    let mut parts = line.splitn(4, ' ');
    let kind = parts.next()?;
    let (number, current) = (parts.next()?.parse().ok()?, parts.next()? == "1");
    // A disc isn't played with no sound: the player's own button mutes it.
    let offered = kind == of && !(kind == "audio" && number < 0);
    offered.then(|| (number, current, parts.next().unwrap_or_default().trim()))
}

fn named(kind: &str, number: i32, name: &str) -> Option<String> {
    Some(match (kind, name) {
        ("subtitle", _) if number < 0 => "Off".into(),
        ("chapter", "") => format!("Chapter {}", number + 1),
        (_, "") => format!("Track {number}"),
        _ => name.to_owned(),
    })
}

/// The player program's command for the choice `id`, if it's among
/// `offered`.
pub fn command(offered: &[ChoiceGroup], id: &str) -> Option<String> {
    let known = offered.iter().flat_map(|g| g.options.iter().chain(&g.actions)).any(|c| c.id == id);
    known.then(|| id.replacen(':', " ", 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disc_offers_its_menu_and_what_there_is_to_choose_between() {
        let lines = "audio -1 0 Disable\naudio 4352 0 Track 1 - [English]\naudio 4353 1 \nsubtitle -1 1 Disable\n\
                     subtitle 4608 0 Track 1 - [French]\nchapter 0 1 \nchapter 1 0 The bridge\nodd";
        let groups = of(lines);
        assert_eq!(palantarr_sdk::choice_problems(&groups), None);
        let labels = |g: &ChoiceGroup| g.options.iter().map(|c| c.label.clone()).collect::<Vec<_>>().join(", ");
        let said: Vec<_> = groups.iter().map(|g| (g.label.as_str(), labels(g), g.current.as_deref())).collect();
        assert_eq!(
            said,
            [
                ("Disc", String::new(), None),
                ("Sound", "Track 1 - [English], Track 4353".into(), Some("audio:4353")),
                ("Subtitles", "Off, Track 1 - [French]".into(), Some("subtitle:-1")),
                ("Chapters", "Chapter 1, The bridge".into(), Some("chapter:0")),
            ]
        );
        assert_eq!(command(&groups, "subtitle:-1").as_deref(), Some("subtitle -1"));
        assert_eq!(command(&groups, "menu").as_deref(), Some("menu"));
        assert_eq!(command(&groups, "audio:-1"), None, "not offered");

        let one = of("audio 1 1 Track 1\nsubtitle -1 1 Disable\nchapter 0 1 ");
        assert_eq!(one.len(), 1, "nothing to choose between: {one:?}");
    }
}
