//! What one call's guest store may take: its memories and tables
//! together, its instances, tables and table elements.

use wasmtime::{ResourceLimiter, StoreLimits, StoreLimitsBuilder};

/// Per call, all its memories and tables together (64 MiB): tables are
/// host memory too, and their own caps allow 1,000 of 1M elements.
const MAX_MEMORY_BYTES: usize = 64 * 1024 * 1024;
/// A table element as counted against [`MAX_MEMORY_BYTES`]: a funcref,
/// a pointer, is wasmtime's widest of the references it is built with.
const TABLE_ELEMENT_BYTES: usize = 8;
/// Per call: core instances, tables and memories a component may make,
/// and table elements (well past what a component needs, far short of
/// what would exhaust the server).
const MAX_INSTANCES: usize = 1_000;
const MAX_TABLES: usize = 1_000;
const MAX_MEMORIES: usize = 100;
const MAX_TABLE_ELEMENTS: usize = 1_000_000;

/// One call's limits: [`StoreLimits`] for each memory, table and count,
/// and [`MAX_MEMORY_BYTES`] for its memories and tables together. Past
/// either, the guest traps.
pub(super) struct GuestLimits {
    each: StoreLimits,
    /// Its memories' and tables' bytes together, growths allowed
    /// included: a growth that then fails traps, so its store runs no
    /// further.
    bytes: usize,
}

impl ResourceLimiter for GuestLimits {
    fn memory_growing(&mut self, current: usize, desired: usize, maximum: Option<usize>) -> wasmtime::Result<bool> {
        let total = self.total_after(current, desired)?;
        let allowed = self.each.memory_growing(current, desired, maximum)?;
        if allowed {
            self.bytes = total;
        }
        Ok(allowed)
    }

    fn memory_grow_failed(&mut self, error: wasmtime::Error) -> wasmtime::Result<()> {
        self.each.memory_grow_failed(error)
    }

    fn table_growing(&mut self, current: usize, desired: usize, maximum: Option<usize>) -> wasmtime::Result<bool> {
        let bytes = |elements: usize| elements.saturating_mul(TABLE_ELEMENT_BYTES);
        let total = self.total_after(bytes(current), bytes(desired))?;
        let allowed = self.each.table_growing(current, desired, maximum)?;
        if allowed {
            self.bytes = total;
        }
        Ok(allowed)
    }

    fn table_grow_failed(&mut self, error: wasmtime::Error) -> wasmtime::Result<()> {
        self.each.table_grow_failed(error)
    }

    fn instances(&self) -> usize {
        self.each.instances()
    }

    fn tables(&self) -> usize {
        self.each.tables()
    }

    fn memories(&self) -> usize {
        self.each.memories()
    }
}

impl GuestLimits {
    /// A fresh call's limits.
    pub(super) fn new() -> Self {
        let each = StoreLimitsBuilder::new()
            .memory_size(MAX_MEMORY_BYTES)
            .instances(MAX_INSTANCES)
            .tables(MAX_TABLES)
            .memories(MAX_MEMORIES)
            .table_elements(MAX_TABLE_ELEMENTS)
            .trap_on_grow_failure(true)
            .build();
        GuestLimits { each, bytes: 0 }
    }

    /// Its bytes together once a memory or table of `current` bytes takes
    /// `desired`, refused past [`MAX_MEMORY_BYTES`].
    fn total_after(&self, current: usize, desired: usize) -> wasmtime::Result<usize> {
        let total = self.bytes.saturating_sub(current).saturating_add(desired);
        if total > MAX_MEMORY_BYTES {
            wasmtime::bail!("its memories and tables would take {total} bytes together, past {MAX_MEMORY_BYTES}");
        }
        Ok(total)
    }
}

#[cfg(test)]
mod tests {
    use wasmtime::{Engine, Instance, Module, Store};

    use super::*;

    /// A module of `memories` memories, each of 600 pages (37.5 MiB), and
    /// `tables` funcref tables, each of 1,000,000 elements.
    fn module_of(memories: u8, tables: u8) -> Vec<u8> {
        let mut bytes = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
        if tables > 0 {
            bytes.extend([0x04, 1 + 5 * tables, tables]);
            for _ in 0..tables {
                bytes.extend([0x70, 0x00, 0xc0, 0x84, 0x3d]); // funcref, no maximum, 1,000,000
            }
        }
        if memories > 0 {
            bytes.extend([0x05, 1 + 3 * memories, memories]);
            for _ in 0..memories {
                bytes.extend([0x00, 0xd8, 0x04]); // no maximum, a minimum of 600 pages
            }
        }
        bytes
    }

    fn instantiates(memories: u8, tables: u8) -> bool {
        let engine = Engine::default();
        let module = Module::new(&engine, module_of(memories, tables)).expect("the module compiles");
        let mut store = Store::new(&engine, GuestLimits::new());
        store.limiter(|limits| limits);
        Instance::new(&mut store, &module, &[]).is_ok()
    }

    #[test]
    fn the_memory_cap_is_for_all_a_calls_memories_together() {
        assert!(instantiates(1, 0), "one memory within the cap");
        assert!(!instantiates(2, 0), "two, each within it but past it together");
    }

    #[test]
    fn tables_count_against_the_same_cap() {
        assert!(instantiates(0, 4), "4M elements, 32 MB, within the cap");
        assert!(!instantiates(0, 9), "9M elements, 72 MB, each table within its own cap");
        assert!(!instantiates(1, 4), "a memory and tables, each within it but past it together");
    }
}
