#![no_main]

use libfuzzer_sys::fuzz_target;

// Any text parses as an episode's or a series folder's name, without
// panicking or hanging.
fuzz_target!(|name: &str| {
    palantarr_titles::episode::parse(name);
    palantarr_titles::episode::parse_series_folder(name);
});
