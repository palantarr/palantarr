//! The platforms Games has by default: those known
//! ([`palantarr_titles::platform`]), each with its icon.

use palantarr_titles::platform::PLATFORMS;

use crate::PlatformConfig;

/// Each platform's icon: its text and colour.
const BADGES: &[(&str, &str, &str)] = &[
    ("pc", "PC", "4f46e5"),
    ("snes", "SFC", "7c3aed"),
    ("gb", "GB", "4d7c0f"),
    ("gbc", "GBC", "c026d3"),
    ("gba", "GBA", "2563eb"),
    ("ps1", "PS1", "0f766e"),
    ("switch", "NSW", "dc2626"),
    ("nes", "NES", "b91c1c"),
    ("n64", "N64", "15803d"),
    ("nds", "NDS", "475569"),
    ("3ds", "3DS", "be123c"),
    ("gamecube", "GC", "6d28d9"),
    ("wii", "Wii", "0284c7"),
    ("ps2", "PS2", "1d4ed8"),
    ("psp", "PSP", "334155"),
    ("megadrive", "MD", "1e40af"),
    ("mastersystem", "SMS", "9f1239"),
    ("gamegear", "GG", "0e7490"),
    ("dreamcast", "DC", "c2410c"),
    ("saturn", "SAT", "3f3f46"),
    ("arcade", "ARC", "a16207"),
    ("fds", "FDS", "991b1b"),
    ("virtualboy", "VB", "b91c1c"),
    ("pokemini", "PM", "ca8a04"),
    ("wiiu", "WiiU", "0891b2"),
    ("ps3", "PS3", "1e293b"),
    ("psvita", "VITA", "1e3a8a"),
    ("sg1000", "SG", "b45309"),
    ("segacd", "MCD", "1e3a8a"),
    ("sega32x", "32X", "7f1d1d"),
    ("pcengine", "PCE", "ea580c"),
    ("pcenginecd", "PCD", "c2410c"),
    ("supergrafx", "SGX", "9a3412"),
    ("pcfx", "PCFX", "86198f"),
    ("neogeo", "NEO", "b45309"),
    ("neogeocd", "NCD", "92400e"),
    ("ngp", "NGP", "0f766e"),
    ("ngpc", "NGPC", "0d9488"),
    ("wonderswan", "WS", "475569"),
    ("wonderswancolor", "WSC", "7e22ce"),
    ("atari2600", "2600", "92400e"),
    ("atari5200", "5200", "1d4ed8"),
    ("atari7800", "7800", "be123c"),
    ("lynx", "LYNX", "b45309"),
    ("jaguar", "JAG", "991b1b"),
    ("atarist", "ST", "166534"),
    ("3do", "3DO", "a16207"),
    ("colecovision", "COL", "1f2937"),
    ("intellivision", "INTV", "78350f"),
    ("odyssey2", "O2", "713f12"),
    ("channelf", "CHF", "3f6212"),
    ("vectrex", "VEC", "111827"),
    ("xbox", "XB", "15803d"),
    ("xbox360", "360", "4d7c0f"),
    ("amiga", "AMI", "b91c1c"),
    ("amigacd32", "CD32", "9f1239"),
    ("c64", "C64", "6b4f2a"),
    ("c128", "C128", "57534e"),
    ("vic20", "VIC", "7c2d12"),
    ("plus4", "PL4", "44403c"),
    ("pet", "PET", "365314"),
    ("zxspectrum", "ZX", "0f172a"),
    ("zx81", "ZX81", "27272a"),
    ("amstradcpc", "CPC", "155e75"),
    ("apple2", "A2", "4d7c0f"),
    ("msx", "MSX", "1e40af"),
    ("msx2", "MSX2", "3730a3"),
    ("x68000", "X68K", "334155"),
    ("dos", "DOS", "18181b"),
    ("mame2003", "M03", "854d0e"),
    ("naomi", "NAO", "c2410c"),
    ("atomiswave", "ATO", "be185d"),
    ("model2", "M2", "0369a1"),
    ("model3", "M3", "075985"),
];

/// Starter platform definitions used when no custom `platforms` list is configured.
pub fn default_platforms() -> Vec<PlatformConfig> {
    let icon = |id: &str| BADGES.iter().find(|b| b.0 == id).map(|(_, code, fill)| badge_icon(code, fill));
    PLATFORMS
        .iter()
        .map(|p| PlatformConfig {
            id: p.id.into(),
            name: p.name.into(),
            folder: p.id.into(),
            extensions: p.extensions.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(","),
            icon: icon(p.id),
        })
        .collect()
}

fn badge_icon(code: &str, fill: &str) -> String {
    format!(
        "data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><rect x='2' y='4' width='20' height='16' rx='4' fill='%23{fill}'/><text x='12' y='15' text-anchor='middle' font-family='sans-serif' font-size='7.5' font-weight='700' fill='%23ffffff'>{code}</text></svg>"
    )
}
