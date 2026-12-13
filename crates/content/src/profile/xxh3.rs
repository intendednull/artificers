//! `XXH3_64` (default secret, seed 0) for profile checksums and content hashes: the workspace's
//! `xxhash-rust`, the same implementation behind `sim::sim_id` and `Tables::compute_content_hash`.
//! Prof-1-pure first hand-rolled it to avoid a dependency change; the PM switched it to the
//! workspace crate at merge so there is one implementation.

pub use xxhash_rust::xxh3::xxh3_64;
