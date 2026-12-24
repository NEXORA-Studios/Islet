//! Deterministic scene primitives shared by all themes:
//!
//! - seeded RNG and coordinate hashes ([`rng`])
//! - value noise / fBm and the tileable RGBA noise image ([`noise`])
//! - the CPU signed-distance field around desktop icons and its cross-fade ([`field`])
//! - the renderer-agnostic theme runtime trait ([`theme`])

pub mod field;
pub mod noise;
pub mod package_runtime;
pub mod rng;
pub mod theme;

pub use field::{compute_field, Field, MorphField, FIELD_STEP, MORPH_MS, MORPH_OPENING_MS};
pub use noise::{fbm, make_noise_image, tile_fbm, tile_noise, vnoise, NoiseImage};
pub use package_runtime::{PackageFieldConfig, PackageRuntime};
pub use rng::{hash_u32, hash_unit, Rng64};
pub use theme::ThemeRuntime;
