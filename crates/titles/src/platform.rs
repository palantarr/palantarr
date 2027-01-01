//! The systems games are for, as folders, catalogues and files name them:
//! what a manager files a game by and what a file is tagged with
//! (`platform:gba`), once.

/// A system games are for.
#[derive(Debug, PartialEq, Eq)]
pub struct Platform {
    pub id: &'static str,
    pub name: &'static str,
    /// What else its folder, or a catalogue, calls it, as [`key`]s.
    pub also: &'static [&'static str],
    /// Its files' extensions, lower case, no dot.
    pub extensions: &'static [&'static str],
}

/// Of those keeping an extension, the likeliest is first.
pub const PLATFORMS: &[Platform] = &[
    Platform {
        id: "pc",
        name: "PC",
        also: &["windows", "pcwindows", "pcmicrosoftwindows"],
        extensions: &["zip", "7z", "iso", "exe", "appimage"],
    },
    Platform {
        id: "snes",
        name: "SNES",
        also: &[
            "sfc",
            "superfamicom",
            "supernes",
            "supernintendo",
            "supernintendoentertainmentsystem",
            "nintendosupernintendoentertainmentsystem",
        ],
        extensions: &["sfc", "smc", "zip"],
    },
    Platform { id: "gb", name: "Game Boy", also: &["nintendogameboy"], extensions: &["gb", "zip"] },
    Platform { id: "gbc", name: "Game Boy Color", also: &["nintendogameboycolor"], extensions: &["gbc", "zip"] },
    Platform { id: "gba", name: "Game Boy Advance", also: &["nintendogameboyadvance"], extensions: &["gba", "zip"] },
    Platform {
        id: "ps1",
        name: "PlayStation",
        also: &["psx", "psone", "playstation1", "sonyplaystation"],
        extensions: &["chd", "cue", "bin", "pbp", "iso"],
    },
    Platform {
        id: "switch",
        name: "Nintendo Switch",
        also: &["nsw", "nintendonintendoswitch"],
        extensions: &["nsp", "xci", "nsz", "nro"],
    },
    Platform {
        id: "nes",
        name: "NES",
        also: &["famicom", "nintendoentertainmentsystem", "nintendonintendoentertainmentsystem"],
        extensions: &["nes", "unf", "unif", "zip"],
    },
    Platform {
        id: "n64",
        name: "Nintendo 64",
        also: &["nintendonintendo64"],
        extensions: &["z64", "n64", "v64", "zip"],
    },
    Platform { id: "nds", name: "Nintendo DS", also: &["ds", "nintendonintendods"], extensions: &["nds", "zip"] },
    Platform {
        id: "3ds",
        name: "Nintendo 3DS",
        also: &["n3ds", "nintendonintendo3ds"],
        extensions: &["3ds", "cci", "cia", "3dsx", "zip"],
    },
    Platform {
        id: "gamecube",
        name: "GameCube",
        also: &["gc", "ngc", "nintendogamecube"],
        extensions: &["iso", "rvz", "gcm", "gcz", "ciso", "dol"],
    },
    Platform {
        id: "wii",
        name: "Wii",
        also: &["nintendowii"],
        extensions: &["iso", "rvz", "wbfs", "gcz", "ciso", "dol"],
    },
    Platform {
        id: "ps2",
        name: "PlayStation 2",
        also: &["sonyplaystation2"],
        extensions: &["iso", "chd", "cso", "cue", "bin"],
    },
    Platform {
        id: "psp",
        name: "PlayStation Portable",
        also: &["sonyplaystationportable"],
        extensions: &["iso", "cso", "chd", "pbp"],
    },
    Platform {
        id: "megadrive",
        name: "Mega Drive",
        also: &["genesis", "md", "segagenesis", "segamegadrive", "megadrivegenesis", "segamegadrivegenesis"],
        extensions: &["md", "gen", "smd", "bin", "zip"],
    },
    Platform {
        id: "mastersystem",
        name: "Master System",
        also: &["sms", "segamastersystem", "segamastersystemmarkiii"],
        extensions: &["sms", "zip"],
    },
    Platform { id: "gamegear", name: "Game Gear", also: &["gg", "segagamegear"], extensions: &["gg", "zip"] },
    Platform {
        id: "dreamcast",
        name: "Dreamcast",
        also: &["dc", "segadreamcast"],
        extensions: &["chd", "gdi", "cdi", "cue", "bin"],
    },
    Platform { id: "saturn", name: "Saturn", also: &["segasaturn"], extensions: &["chd", "cue", "bin", "iso"] },
    Platform { id: "arcade", name: "Arcade", also: &["mame", "fbneo"], extensions: &["zip", "7z", "chd"] },
    Platform {
        id: "fds",
        name: "Famicom Disk System",
        also: &["familycomputerdisksystem", "nintendofamilycomputerdisksystem"],
        extensions: &["fds", "zip"],
    },
    Platform {
        id: "virtualboy",
        name: "Virtual Boy",
        also: &["vb", "nintendovirtualboy"],
        extensions: &["vb", "vboy", "bin", "zip"],
    },
    Platform {
        id: "pokemini",
        name: "Pokémon Mini",
        also: &["pokemonmini", "nintendopokemonmini"],
        extensions: &["min", "zip"],
    },
    Platform { id: "wiiu", name: "Wii U", also: &["nintendowiiu"], extensions: &["wua", "wux", "wud", "rpx"] },
    Platform { id: "ps3", name: "PlayStation 3", also: &["sonyplaystation3"], extensions: &["iso", "pkg"] },
    Platform {
        id: "psvita",
        name: "PlayStation Vita",
        also: &["vita", "sonyplaystationvita"],
        extensions: &["vpk", "zip"],
    },
    Platform { id: "sg1000", name: "SG-1000", also: &["segasg1000"], extensions: &["sg", "bin", "zip"] },
    Platform {
        id: "segacd",
        name: "Mega CD",
        also: &["segamegacd", "segamegacdsegacd"],
        extensions: &["chd", "cue", "bin", "iso"],
    },
    Platform { id: "sega32x", name: "32X", also: &["32x", "sega32x"], extensions: &["32x", "bin", "zip"] },
    Platform {
        id: "pcengine",
        name: "PC Engine",
        also: &["pce", "tg16", "turbografx16", "turbografx16pcengine", "necpcengine", "necpcengineturbografx16"],
        extensions: &["pce", "bin", "zip"],
    },
    Platform {
        id: "pcenginecd",
        name: "PC Engine CD",
        also: &["pcecd", "tgcd", "tg16cd", "turbografxcd", "turbografx16pcenginecd", "necpcenginecdturbografxcd"],
        extensions: &["chd", "cue", "bin", "iso"],
    },
    Platform {
        id: "supergrafx",
        name: "SuperGrafx",
        also: &["sgx", "pcenginesupergrafx", "necpcenginesupergrafx"],
        extensions: &["sgx", "pce", "zip"],
    },
    Platform { id: "pcfx", name: "PC-FX", also: &["necpcfx"], extensions: &["chd", "cue", "bin"] },
    Platform {
        id: "neogeo",
        name: "Neo Geo",
        also: &["neogeomvs", "neogeoaes", "snkneogeo"],
        extensions: &["zip", "7z"],
    },
    Platform { id: "neogeocd", name: "Neo Geo CD", also: &["snkneogeocd"], extensions: &["chd", "cue", "bin", "iso"] },
    Platform { id: "ngp", name: "Neo Geo Pocket", also: &["snkneogeopocket"], extensions: &["ngp", "zip"] },
    Platform { id: "ngpc", name: "Neo Geo Pocket Color", also: &["snkneogeopocketcolor"], extensions: &["ngc", "zip"] },
    Platform {
        id: "wonderswan",
        name: "WonderSwan",
        also: &["wswan", "ws", "bandaiwonderswan"],
        extensions: &["ws", "zip"],
    },
    Platform {
        id: "wonderswancolor",
        name: "WonderSwan Color",
        also: &["wswanc", "wsc", "bandaiwonderswancolor"],
        extensions: &["wsc", "zip"],
    },
    Platform { id: "atari2600", name: "Atari 2600", also: &["a2600"], extensions: &["a26", "bin", "zip"] },
    Platform { id: "atari5200", name: "Atari 5200", also: &["a5200"], extensions: &["a52", "bin", "zip"] },
    Platform { id: "atari7800", name: "Atari 7800", also: &["a7800"], extensions: &["a78", "bin", "zip"] },
    Platform { id: "lynx", name: "Atari Lynx", also: &[], extensions: &["lnx", "zip"] },
    Platform { id: "jaguar", name: "Atari Jaguar", also: &[], extensions: &["j64", "jag", "rom", "bin", "zip"] },
    Platform {
        id: "atarist",
        name: "Atari ST",
        also: &["ataristste"],
        extensions: &["st", "stx", "msa", "dim", "zip"],
    },
    Platform {
        id: "3do",
        name: "3DO",
        also: &["3dointeractivemultiplayer", "panasonic3dointeractivemultiplayer"],
        extensions: &["chd", "cue", "bin", "iso"],
    },
    Platform {
        id: "colecovision",
        name: "ColecoVision",
        also: &["coleco", "colecocolecovision"],
        extensions: &["col", "cv", "rom", "bin", "zip"],
    },
    Platform {
        id: "intellivision",
        name: "Intellivision",
        also: &["mattelintellivision"],
        extensions: &["int", "rom", "bin", "zip"],
    },
    Platform {
        id: "odyssey2",
        name: "Odyssey 2",
        also: &["videopac", "odyssey2videopacg7000", "magnavoxodyssey2"],
        extensions: &["bin", "zip"],
    },
    Platform { id: "channelf", name: "Channel F", also: &["fairchildchannelf"], extensions: &["chf", "bin", "zip"] },
    Platform { id: "vectrex", name: "Vectrex", also: &["gcevectrex"], extensions: &["vec", "bin", "zip"] },
    Platform { id: "xbox", name: "Xbox", also: &["microsoftxbox"], extensions: &["iso"] },
    Platform { id: "xbox360", name: "Xbox 360", also: &["x360", "microsoftxbox360"], extensions: &["iso", "xex"] },
    Platform {
        id: "amiga",
        name: "Amiga",
        also: &["amiga500", "amiga600", "amiga1200", "commodoreamiga"],
        extensions: &["adf", "adz", "dms", "ipf", "hdf", "hdz", "lha", "zip", "7z"],
    },
    Platform {
        id: "amigacd32",
        name: "Amiga CD32",
        also: &["cd32", "commodoreamigacd32"],
        extensions: &["chd", "cue", "bin", "iso"],
    },
    Platform {
        id: "c64",
        name: "Commodore 64",
        also: &["commodorec64128max", "commodorecommodore64"],
        extensions: &["d64", "t64", "g64", "d71", "d81", "nib", "crt", "prg", "p00", "tap", "zip", "7z"],
    },
    Platform {
        id: "c128",
        name: "Commodore 128",
        also: &["commodorecommodore128"],
        extensions: &["d64", "g64", "d71", "d81", "prg", "crt", "zip", "7z"],
    },
    Platform {
        id: "vic20",
        name: "Commodore VIC-20",
        also: &["vic20", "commodorevic20"],
        extensions: &["d64", "t64", "prg", "crt", "tap", "zip", "7z"],
    },
    Platform {
        id: "plus4",
        name: "Commodore Plus/4",
        also: &["plus4", "commodoreplus4"],
        extensions: &["d64", "t64", "prg", "tap", "zip", "7z"],
    },
    Platform {
        id: "pet",
        name: "Commodore PET",
        also: &["commodorepet"],
        extensions: &["d64", "d80", "d82", "prg", "tap", "zip", "7z"],
    },
    Platform {
        id: "zxspectrum",
        name: "ZX Spectrum",
        also: &["spectrum", "sinclairzxspectrum"],
        extensions: &["tzx", "tap", "z80", "sna", "szx", "trd", "scl", "dsk", "zip"],
    },
    Platform { id: "zx81", name: "ZX81", also: &["sinclairzx81"], extensions: &["p", "tzx", "zip"] },
    Platform {
        id: "amstradcpc",
        name: "Amstrad CPC",
        also: &["cpc"],
        extensions: &["dsk", "cdt", "sna", "cpr", "zip"],
    },
    Platform {
        id: "apple2",
        name: "Apple II",
        also: &["appleii"],
        extensions: &["dsk", "do", "po", "nib", "woz", "2mg", "zip"],
    },
    Platform {
        id: "msx",
        name: "MSX",
        also: &["msx1", "microsoftmsx"],
        extensions: &["rom", "dsk", "cas", "mx1", "zip"],
    },
    Platform { id: "msx2", name: "MSX2", also: &["microsoftmsx2"], extensions: &["rom", "dsk", "cas", "mx2", "zip"] },
    Platform {
        id: "x68000",
        name: "Sharp X68000",
        also: &["x68k", "x68000"],
        extensions: &["dim", "xdf", "hdm", "2hd", "d88", "zip"],
    },
    Platform {
        id: "dos",
        name: "DOS",
        also: &["msdos"],
        extensions: &["zip", "7z", "dosz", "iso", "img", "cue", "chd"],
    },
    Platform { id: "mame2003", name: "MAME 2003", also: &["mame2003plus"], extensions: &["zip"] },
    Platform { id: "naomi", name: "Naomi", also: &["seganaomi"], extensions: &["zip", "7z", "chd"] },
    Platform { id: "atomiswave", name: "Atomiswave", also: &["sammyatomiswave"], extensions: &["zip", "7z"] },
    Platform { id: "model2", name: "Model 2", also: &["segamodel2"], extensions: &["zip", "7z"] },
    Platform { id: "model3", name: "Model 3", also: &["segamodel3"], extensions: &["zip", "7z"] },
];

/// Extensions other media's files have too: an archive or a disc image
/// holds anything, a `.cue` an audio CD's tracks. One alone says little.
pub const SHARED_EXTENSIONS: &[&str] = &["zip", "7z", "rar", "tar", "gz", "iso", "img", "bin", "cue"];

/// Extensions that are a game's only in its platform's folder: a Mega Drive
/// ROM's `.md` is a text file's anywhere else, a cartridge's `.crt` a
/// certificate's. A download may say so in its header instead ([`headed`]).
pub const FOLDER_ONLY: &[&str] = &[
    "md", "cas", "col", "crt", "cv", "dim", "do", "dsk", "hdf", "int", "lha", "min", "nib", "p", "pkg", "po", "prg",
    "rom", "sna", "st", "tap", "vb", "vpk", "z80",
];

/// Where a ROM of a [`FOLDER_ONLY`] extension says its platform: the
/// platform's id, the extension, and what its file holds from which byte.
const HEADERS: &[(&str, &str, usize, &[u8])] =
    &[("megadrive", "md", 0x100, b"SEGA"), ("megadrive", "md", 0x101, b"SEGA")];

/// How much of the start of a file [`headed`] reads.
pub const HEADER: usize = 0x110;

/// Whether a file of extension `ext` (lower case, no dot) may say its
/// platform in its header ([`headed`]).
pub fn has_header(ext: &str) -> bool {
    HEADERS.iter().any(|(_, e, ..)| *e == ext)
}

/// The id of the platform whose ROM a file of extension `ext` starting with
/// `start` is, for one that says so wherever it is.
pub fn headed(ext: &str, start: &[u8]) -> Option<&'static str> {
    let says = |at: usize, what: &[u8]| start.get(at..).is_some_and(|rest| rest.starts_with(what));
    HEADERS.iter().find(|(_, e, at, what)| *e == ext && says(*at, what)).map(|(id, ..)| *id)
}

impl Platform {
    /// Whether `key` is one of its names'.
    pub fn called(&self, key: &str) -> bool {
        self.id == key || self::key(self.name) == key || self.also.contains(&key)
    }

    /// Whether its files have extension `ext` (lower case, no dot).
    pub fn keeps(&self, ext: &str) -> bool {
        self.extensions.contains(&ext)
    }
}

/// `name` as names are compared: lower case, without spaces or punctuation
/// (`Mega Drive`, `mega-drive`: `megadrive`).
pub fn key(name: &str) -> String {
    name.chars().filter(|c| !c.is_ascii() || c.is_ascii_alphanumeric()).collect::<String>().to_lowercase()
}

/// The platform called `name`, by any of its names.
pub fn named(name: &str) -> Option<&'static Platform> {
    let key = key(name);
    PLATFORMS.iter().find(|p| p.called(&key))
}

/// Whether `a` and `b` ([`key`]s) are names of one platform.
pub fn same(a: &str, b: &str) -> bool {
    PLATFORMS.iter().any(|p| p.called(a) && p.called(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rom_says_its_platform_in_its_header_and_a_text_file_doesnt() {
        let rom = |at: usize| [vec![0; at], b"SEGA GENESIS".to_vec()].concat();
        for start in [rom(0x100), rom(0x101)] {
            assert_eq!(headed("md", &start), Some("megadrive"));
            assert_eq!(headed("txt", &start), None);
        }
        for start in [b"# SEGA".to_vec(), vec![], rom(0x80)] {
            assert_eq!(headed("md", &start), None);
        }
        for (id, ext, at, what) in HEADERS {
            assert!(PLATFORMS.iter().any(|p| p.id == *id && p.keeps(ext)), "{id}");
            assert!(FOLDER_ONLY.contains(ext) && has_header(ext) && at + what.len() <= HEADER, "{ext}");
        }
    }

    #[test]
    fn a_platform_is_known_by_any_of_its_names_and_no_two_share_one() {
        for name in ["psx", "PS1", "PlayStation", "Sony PlayStation", "playstation-1"] {
            assert_eq!(named(name).map(|p| p.id), Some("ps1"), "{name}");
        }
        assert_eq!(named("Holiday photos"), None);
        assert_eq!(named(""), None);
        let mut names: Vec<String> = PLATFORMS
            .iter()
            .flat_map(|p| {
                let own: std::collections::BTreeSet<String> =
                    p.also.iter().map(|a| (*a).to_owned()).chain([key(p.id), key(p.name)]).collect();
                own
            })
            .collect();
        let all = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all);
    }
}
