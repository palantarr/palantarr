//! Every native manager through seeded runs of what people do, no byte of
//! its library lost at any step ([`palantarr_managers_tests::long_run`]).
//! `PALANTARR_LONG_RUN_SECS` runs new ones for that long;
//! `PALANTARR_LONG_RUN_SEED` runs one again. What a seed finds is a fixed case
//! after, by its steps: what a seed draws changes as steps are added.

use palantarr_managers_tests::long_run::{
    hold, hold_found, kinds,
    steps::{Fault, Step, Which},
};

#[test]
fn movies_loses_nothing() {
    hold(&kinds::movies());
}

#[test]
fn tv_loses_nothing() {
    hold(&kinds::tv());
}

#[test]
fn comics_loses_nothing() {
    hold(&kinds::comics());
}

#[test]
fn games_loses_nothing() {
    hold(&kinds::games());
}

/// A game's first file, of a grade.
fn first(grade: usize) -> Which {
    Which { title: 0, part: 0, grade, copy: 0 }
}

/// Seed 12: a scan with a new file, its hints asked for undeclared.
#[test]
fn a_new_file_is_no_failed_scan() {
    let steps = [Step::Put(Which { copy: 1, ..first(0) })];
    hold_found(&kinds::games(), &steps);
    hold_found(&kinds::comics(), &steps);
}

/// Seed 1: a pack's one file, imported by the scan after its title is asked
/// for.
#[test]
fn a_file_a_scan_imports_is_known_as_the_next_scan_knows_it() {
    let steps = [Step::Pack { file: first(0) }, Step::Request(0)];
    hold_found(&kinds::games(), &steps);
    hold_found(&kinds::comics(), &steps);
}

/// Seed 9: one download imported for two titles, one of them removed and
/// its file left: the other's copy.
#[test]
fn a_file_left_by_a_title_removed_is_kept_as_the_copy_it_is() {
    let steps = [
        Step::Request(0),
        Step::Request(2),
        Step::Finish { file: Which { copy: 1, ..first(2) }, named: false, folder: false },
        Step::Rename(7, 0),
        Step::Scan,
        Step::Remove(5, false),
    ];
    hold_found(&kinds::games(), &steps);
}

/// Seed 1798582878000013: a file renamed in its case alone is the same file,
/// not another copy of its title.
#[test]
fn a_file_renamed_in_case_is_still_its_titles_file() {
    let steps = [
        Step::Request(0),
        Step::Appear(Which { copy: 1, ..first(3) }),
        Step::Scan,
        Step::Request(2),
        Step::Pack { file: Which { copy: 1, ..first(1) } },
        Step::Rename(1, 1),
        Step::Scan,
        Step::Pick(Which { title: 2, copy: 1, ..first(4) }),
    ];
    hold_found(&kinds::games(), &steps);
    hold_found(&kinds::comics(), &steps);
}

/// Seed 1798428601000175: one title's file deleted, another's renamed to
/// its place.
#[test]
fn a_file_renamed_to_a_deleted_ones_place_is_still_its_titles() {
    let steps = [
        Step::Request(0),
        Step::Finish { file: first(3), named: false, folder: false },
        Step::Remove(5, false),
        Step::Rename(3, 0),
        Step::Scan,
        Step::Pick(first(2)),
        Step::Delete(4),
        Step::Rename(6, 0),
    ];
    hold_found(&kinds::games(), &steps);
    hold_found(&kinds::comics(), &steps);
}

/// The same seed's films: one of many files a scan passes over has no
/// record, and is named in the run's details, past the few its message
/// names.
#[test]
fn a_file_with_no_record_is_named_by_the_scan() {
    let of = |title, grade, copy| Which { title, grade, copy, part: 0 };
    let finish = |file, folder| Step::Finish { file, named: false, folder };
    let steps = [
        Step::Request(0),
        Step::Appear(of(0, 3, 1)),
        Step::Scan,
        Step::Rename(1, 1),
        finish(of(1, 4, 0), true),
        finish(of(2, 0, 0), false),
        Step::Put(of(1, 2, 1)),
        Step::Put(of(1, 1, 1)),
        finish(of(3, 1, 0), true),
        Step::Appear(of(0, 3, 0)),
        Step::Scan,
        Step::Delete(2),
        Step::Rename(2, 0),
        Step::Pick(of(1, 4, 1)),
    ];
    hold_found(&kinds::movies(), &steps);
}

/// Seed 1798587970000001: of two copies as good, the one its title has stays
/// its file at the next scan.
#[test]
fn a_copy_as_good_is_not_swapped_for_its_titles_file() {
    let steps = [
        Step::Pick(Which { copy: 1, ..first(2) }),
        Step::Interrupted(Which { title: 3, copy: 1, ..first(4) }, 5),
        Step::Put(Which { copy: 1, ..first(3) }),
        Step::Request(3),
        Step::Scan,
        Step::Rename(4, 4),
        Step::Again(2),
    ];
    hold_found(&kinds::games(), &steps);
}

/// Seed 1798588181000008: a title asked for that's kept, another's file
/// taken for its own beside it, keeps what it has.
#[test]
fn a_title_kept_is_not_written_over_when_asked_for() {
    let steps = [
        Step::Request(2),
        Step::Mispick(Which { title: 2, copy: 1, ..first(0) }, 3),
        Step::Put(Which { title: 3, copy: 1, ..first(0) }),
        Step::Scan,
        Step::Request(3),
    ];
    hold_found(&kinds::games(), &steps);
    hold_found(&kinds::comics(), &steps);
}

/// Seed 1798590061000005: a file renamed as another game, its own title sent
/// a better one before the next scan: each has its file.
#[test]
fn a_file_renamed_and_replaced_before_a_scan_is_what_its_name_says() {
    let steps = [
        Step::Request(0),
        Step::Finish { file: Which { copy: 1, ..first(1) }, named: true, folder: false },
        Step::Scan,
        Step::Rename(3, 0),
        Step::Finish { file: first(3), named: false, folder: true },
    ];
    hold_found(&kinds::games(), &steps);
}

/// Seed 1798593615000004: where case is heeded, a title's file and one of
/// its name in lower case are two, and stay so.
#[test]
fn two_files_whose_names_differ_in_case_are_both_kept() {
    let steps = [
        Step::Mispick(Which { title: 2, copy: 1, ..first(0) }, 1),
        Step::Rename(2, 1),
        Step::Finish { file: Which { title: 1, copy: 1, ..first(1) }, named: false, folder: false },
        Step::Rename(2, 1),
    ];
    hold_found(&kinds::games(), &steps);
    hold_found(&kinds::comics(), &steps);
}

/// Seed 1798593983000010: a file renamed as another game, replaced while the
/// recycle folder can't be written to: left, and what its name says.
#[test]
fn a_file_replaced_that_cant_be_recycled_is_what_its_name_says() {
    let steps = [
        Step::Pick(Which { title: 2, ..first(0) }),
        Step::Rename(6, 0),
        Step::Scan,
        Step::Failing(Fault::Recycle),
        Step::Finish { file: Which { copy: 1, ..first(2) }, named: false, folder: false },
    ];
    hold_found(&kinds::games(), &steps);
}

/// Seed 1798594177000032: a film's better file, brought where its folder's
/// name differs in case, is kept as the disk calls it.
#[test]
fn a_file_brought_to_a_name_in_another_case_is_kept_as_the_disk_calls_it() {
    let of = |title, grade| Which { title, ..first(grade) };
    let finish = |file, folder| Step::Finish { file, named: false, folder };
    let steps = [
        Step::Put(of(3, 2)),
        Step::Rename(2, 1),
        Step::Scan,
        finish(of(3, 4), false),
        Step::Monitor(2, true),
        finish(of(3, 0), true),
    ];
    hold_found(&kinds::movies(), &steps);
}

/// Seed 1798594451000033: the same of a series' episode here already, its
/// pack brought again.
#[test]
fn a_file_brought_again_under_a_name_in_another_case_is_kept_as_the_disk_calls_it() {
    let steps = [
        Step::Put(first(1)),
        Step::Pack { file: Which { part: 1, copy: 1, ..first(4) } },
        Step::Scan,
        Step::Rename(1, 1),
        Step::Remove(3, false),
    ];
    hold_found(&kinds::tv(), &steps);
}
