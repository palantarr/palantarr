#![no_main]

use libfuzzer_sys::fuzz_target;

// Any text parses as a film's name, without panicking or hanging.
fuzz_target!(|name: &str| {
    palantarr_titles::film::parse(name);
});
