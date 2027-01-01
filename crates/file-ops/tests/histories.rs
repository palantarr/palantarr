//! Random histories of two devices sharing one store, each step done as
//! `steps` says: nothing a pass saw is ever lost, nothing is deleted but
//! by choice, and once nothing waits both devices hold the same files.
#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};

use palantarr_file_ops::steps::{Folder, Keep, Sides, Step, Why};
use palantarr_sdk::testing::Gen;

const NAMES: &[&str] = &["one", "One", "two", "two/three", "nul", "saves/four"];

#[derive(Default)]
struct Store {
    files: BTreeMap<String, String>,
    /// Second copies of what changed on both.
    copies: BTreeSet<String>,
}

#[derive(Default)]
struct Device {
    /// Whether its disk finds `One` by `one`.
    ignores_case: bool,
    disk: BTreeMap<String, String>,
    agreed: BTreeMap<String, String>,
    recycled: BTreeSet<String>,
}

impl Device {
    /// A program writes `content`: into the file its disk finds by `name`.
    /// One whose name is a folder there, or a folder a file, isn't made.
    fn write(&mut self, name: &str, content: String) {
        let same = |a: &str, b: &str| if self.ignores_case { a.eq_ignore_ascii_case(b) } else { a == b };
        let under = |a: &str, b: &str| a.split_once('/').is_some_and(|(dir, _)| same(dir, b));
        if self.disk.keys().any(|n| under(n, name) || under(name, n)) {
            return;
        }
        let there = self.disk.keys().find(|n| same(n, name)).cloned();
        self.disk.insert(there.unwrap_or_else(|| name.to_owned()), content);
    }

    fn look(&self, store: &Store) -> Folder {
        let names = self.disk.keys().chain(self.agreed.keys()).chain(store.files.keys());
        let sides = |n: &String| Sides {
            disk: self.disk.get(n).cloned(),
            agreed: self.agreed.get(n).cloned(),
            stored: store.files.get(n).cloned(),
        };
        Folder { files: names.map(|n| (n.clone(), sides(n))).collect() }
    }

    /// Does `step`, unless a side isn't as it was `seen`.
    fn act(&mut self, store: &mut Store, name: &str, seen: &Sides, step: &Step) -> bool {
        if self.disk.get(name) != seen.disk.as_ref() || store.files.get(name) != seen.stored.as_ref() {
            return false;
        }
        match step {
            Step::Nothing | Step::Ask(_) => return true,
            Step::KeepBoth => {
                store.copies.insert(seen.disk.clone().unwrap());
                return true;
            }
            Step::Agree => {}
            Step::Store { over } => {
                assert_eq!(over, &seen.stored, "what's written over is named");
                self.recycled.extend(over.clone());
                store.files.insert(name.to_owned(), seen.disk.clone().unwrap());
            }
            Step::Place { over } => {
                assert_eq!(over, &seen.disk, "what's written over is named");
                self.recycled.extend(over.clone());
                let clash = self.disk.keys().find(|n| *n != name && n.eq_ignore_ascii_case(name));
                assert!(!self.ignores_case || clash.is_none(), "{name} over {clash:?}");
                self.disk.insert(name.to_owned(), seen.stored.clone().unwrap());
            }
            Step::RemoveHere { gone } => {
                assert_eq!(Some(gone), seen.disk.as_ref());
                self.recycled.insert(self.disk.remove(name).unwrap());
            }
            Step::RemoveStored { gone } => {
                assert_eq!(Some(gone), seen.stored.as_ref());
                self.recycled.insert(store.files.remove(name).unwrap());
            }
        }
        match self.disk.get(name) {
            Some(d) => self.agreed.insert(name.to_owned(), d.clone()),
            None => self.agreed.remove(name),
        };
        true
    }
}

struct World {
    store: Store,
    devices: [Device; 2],
    /// What passes saw, and dealt with.
    seen: BTreeSet<String>,
}

impl World {
    fn pass(&mut self, on: usize, looked: &Folder) {
        let device = &mut self.devices[on];
        let before = (device.disk.len(), self.store.files.len());
        for (name, step) in looked.steps() {
            let sides = &looked.files[name];
            assert!(!matches!(step, Step::RemoveHere { .. } | Step::RemoveStored { .. }), "deleted by itself");
            if device.act(&mut self.store, name, sides, &step) {
                self.seen.extend(sides.disk.iter().chain(&sides.stored).chain(&sides.agreed).cloned());
            }
        }
        assert!(device.disk.len() >= before.0 && self.store.files.len() >= before.1, "a pass took a file away");
    }

    /// Settles what waits on a device, however the user happens to; whether
    /// anything did.
    fn settle(&mut self, on: usize, g: &mut Gen) -> bool {
        let mut any = false;
        let names: Vec<String> = self.devices[on].look(&self.store).files.into_keys().collect();
        for name in names {
            let looked = self.devices[on].look(&self.store);
            let step = looked.settle(&name, g.pick(&[Keep::Disk, Keep::Stored]));
            if !matches!(step, Step::Nothing | Step::Ask(_)) {
                any = true;
                assert!(self.devices[on].act(&mut self.store, &name, &looked.files[&name], &step));
            }
        }
        any
    }

    fn nothing_seen_is_lost(&self, seed: u64) {
        let d = &self.devices;
        for content in &self.seen {
            let kept = self.store.copies.contains(content)
                || self.store.files.values().any(|c| c == content)
                || d.iter().any(|d| d.recycled.contains(content) || d.disk.values().any(|c| c == content));
            assert!(kept, "{content} is nowhere (seed {seed})");
        }
    }
}

#[test]
fn no_byte_seen_is_lost_and_settled_devices_are_the_same() {
    for seed in 1..=3000u64 {
        let mut g = Gen(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut w = World {
            store: Store::default(),
            devices: [Device::default(), Device { ignores_case: true, ..Device::default() }],
            seen: BTreeSet::new(),
        };
        for n in 0..40 {
            let on = g.below(2);
            match g.below(10) {
                // A few contents recur, so the same change happens on both.
                0..=3 => {
                    let content = if g.below(4) == 0 { format!("same {}", g.below(3)) } else { format!("change {n}") };
                    w.devices[on].write(g.pick(NAMES), content);
                }
                4 => {
                    // A program deletes one: its bytes are gone from the disk.
                    w.devices[on].disk.remove(g.pick(NAMES));
                }
                // A pass that looked, then found the other device had acted.
                5 => {
                    let looked = w.devices[on].look(&w.store);
                    let other = w.devices[1 - on].look(&w.store);
                    w.pass(1 - on, &other);
                    w.pass(on, &looked);
                }
                6 => {
                    w.settle(on, &mut g);
                }
                _ => {
                    let looked = w.devices[on].look(&w.store);
                    w.pass(on, &looked);
                }
            }
            // A program writing over what a pass kept elsewhere loses nothing.
            w.nothing_seen_is_lost(seed);
        }
        let mut rounds = 0;
        loop {
            // Twice round: what the second stored reaches the first.
            for on in [0, 1, 0, 1] {
                let looked = w.devices[on].look(&w.store);
                w.pass(on, &looked);
            }
            if !(w.settle(0, &mut g) | w.settle(1, &mut g)) {
                break;
            }
            rounds += 1;
            assert!(rounds < 20, "never settles (seed {seed})");
        }
        w.nothing_seen_is_lost(seed);
        the_same_but_for_names_a_disk_cant_hold(&w, seed);
    }
}

fn the_same_but_for_names_a_disk_cant_hold(w: &World, seed: u64) {
    for d in &w.devices {
        let looked = d.look(&w.store);
        for (name, step) in looked.steps() {
            match step {
                Step::Nothing => assert_eq!(d.disk.get(name), w.store.files.get(name), "{name} (seed {seed})"),
                Step::Ask(Why::SameButForCase(_) | Why::BadName) => assert!(w.store.files.contains_key(name)),
                // Asked to be put back, but its name can't be made here.
                Step::Ask(Why::GoneHere) => {
                    let why = looked.settle(name, Keep::Stored);
                    assert!(matches!(why, Step::Ask(Why::SameButForCase(_) | Why::BadName)), "{name}: {why:?}");
                }
                step => panic!("{name} still wants {step:?} (seed {seed})"),
            }
        }
    }
}
