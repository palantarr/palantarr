#![no_main]

use std::io::Cursor;

use libfuzzer_sys::fuzz_target;

// Any bytes are probed, read as an archive or a disc, judged whole or not and hashed
// without panicking or hanging.
fuzz_target!(|bytes: &[u8]| {
    let len = bytes.len() as u64;
    let _ = palantarr_probe::probe_reader(&mut Cursor::new(bytes), len);
    let _ = palantarr_probe::archive_reader(&mut Cursor::new(bytes), len);
    let _ = palantarr_probe::disc::reader(&mut Cursor::new(bytes), len);
    let _ = palantarr_probe::broken_reader(&mut Cursor::new(bytes), len);
    let _ = palantarr_probe::hash(&mut Cursor::new(bytes), len);
});
