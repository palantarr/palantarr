//! What suits this device, for the app's setup to suggest: the user's own
//! choice always wins.

use serde::Serialize;

/// What setup offers first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Suggests {
    /// It goes places its server can't be reached from.
    pub keep_copy: bool,
    /// Large controls: held in both hands, driven by a pad.
    pub large: bool,
    /// Its network may be one paid for by use.
    pub unmetered_only: bool,
}

impl Suggests {
    /// For this device.
    pub fn here() -> Suggests {
        if cfg!(target_os = "android") {
            return Suggests { keep_copy: true, large: false, unmetered_only: true };
        }
        // told: only what's suggested goes by it, and the user chooses.
        let chassis = std::fs::read_to_string("/sys/class/dmi/id/chassis_type").ok();
        Suggests::computer(std::env::var("SteamDeck").ok().as_deref(), chassis.as_deref())
    }

    /// For a computer: a handheld one if Steam says it's a Deck
    /// (`SteamDeck=1`) or its maker does (the DMI `chassis` type).
    fn computer(steam_deck: Option<&str>, chassis: Option<&str>) -> Suggests {
        /// SMBIOS's "Hand Held".
        const HAND_HELD: &str = "11";
        let handheld = steam_deck == Some("1") || chassis.map(str::trim) == Some(HAND_HELD);
        Suggests { keep_copy: handheld, large: handheld, unmetered_only: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handheld_is_offered_a_copy_and_large_controls() {
        let handheld = Suggests { keep_copy: true, large: true, unmetered_only: false };
        assert_eq!(Suggests::computer(Some("1"), None), handheld);
        assert_eq!(Suggests::computer(None, Some("11\n")), handheld);
        for (deck, chassis) in [(None, None), (Some("0"), Some("10")), (None, Some("3"))] {
            assert_eq!(Suggests::computer(deck, chassis), Suggests::default(), "{deck:?} {chassis:?}");
        }
    }
}
