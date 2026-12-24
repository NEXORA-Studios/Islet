//! Asset manifest requirements and provenance/hash verification.
//!
//! All artwork for Islet is newly created and tracked in `assets/provenance.json`
//! (author, source, license, created date and SHA-256). This crate checks that required
//! assets exist and match their recorded hashes, and reports unrecorded files.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const PROVENANCE_FILE: &str = "provenance.json";
pub const PROVENANCE_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetRecord {
    pub author: String,
    pub source: String,
    pub license: String,
    /// ISO date `YYYY-MM-DD`.
    pub created: String,
    /// Lowercase hex SHA-256 of the file bytes.
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provenance {
    pub version: u32,
    pub files: BTreeMap<String, AssetRecord>,
}

impl Default for Provenance {
    fn default() -> Self {
        Self {
            version: PROVENANCE_VERSION,
            files: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssetRequirement {
    /// Path relative to the assets directory, using `/` separators.
    pub path: &'static str,
    pub kind: &'static str,
}

/// Assets listed as required by `docs/spec/06-assets-and-copy.md`.
pub const REQUIRED_ASSETS: &[AssetRequirement] = &[
    AssetRequirement {
        path: "brand/app-icon.png",
        kind: "brand",
    },
    AssetRequirement {
        path: "brand/tray-16.png",
        kind: "brand",
    },
    AssetRequirement {
        path: "brand/tray-32.png",
        kind: "brand",
    },
    AssetRequirement {
        path: "brand/tray-48.png",
        kind: "brand",
    },
    AssetRequirement {
        path: "greenfield/boy-stand.png",
        kind: "character",
    },
    AssetRequirement {
        path: "greenfield/boy-run.png",
        kind: "character",
    },
    AssetRequirement {
        path: "greenfield/cat.png",
        kind: "character",
    },
    AssetRequirement {
        path: "thumbs/sunrise.png",
        kind: "thumb",
    },
    AssetRequirement {
        path: "thumbs/greenfield.png",
        kind: "thumb",
    },
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssetReport {
    pub checked: usize,
    pub missing_required: Vec<String>,
    pub provenance_missing: Vec<String>,
    pub hash_mismatches: Vec<String>,
    pub unrecorded_files: Vec<String>,
    pub dangling_records: Vec<String>,
}

impl AssetReport {
    pub fn is_ok(&self) -> bool {
        self.missing_required.is_empty()
            && self.provenance_missing.is_empty()
            && self.hash_mismatches.is_empty()
            && self.unrecorded_files.is_empty()
            && self.dangling_records.is_empty()
    }
}

/// Lowercase hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

pub fn sha256_file(path: &Path) -> io::Result<String> {
    let bytes = fs::read(path)?;
    Ok(sha256_hex(&bytes))
}

/// The assets directory shipped with this repository.
pub fn bundled_assets_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets")
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<String>) -> io::Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, out)?;
        } else if path.is_file() {
            if let Ok(rel) = path.strip_prefix(root) {
                let rel = rel.to_string_lossy().replace('\\', "/");
                // Provenance metadata and the folder README are not artwork assets.
                if rel != PROVENANCE_FILE && rel != "README.md" {
                    out.push(rel);
                }
            }
        }
    }
    Ok(())
}

fn read_provenance(root: &Path) -> io::Result<Provenance> {
    let path = root.join(PROVENANCE_FILE);
    if !path.exists() {
        return Ok(Provenance::default());
    }
    let bytes = fs::read(&path)?;
    let provenance: Provenance = serde_json::from_slice(&bytes).map_err(|err| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid provenance file: {err}"),
        )
    })?;
    if provenance.version != PROVENANCE_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unsupported provenance version {}", provenance.version),
        ));
    }
    Ok(provenance)
}

/// Verify required assets, provenance completeness and hashes under `root`.
pub fn verify_assets(root: &Path, requirements: &[AssetRequirement]) -> io::Result<AssetReport> {
    let provenance = read_provenance(root)?;
    let mut report = AssetReport::default();

    for req in requirements {
        report.checked += 1;
        let path = root.join(req.path);
        if !path.is_file() {
            report.missing_required.push(req.path.to_string());
            continue;
        }
        match provenance.files.get(req.path) {
            None => report.provenance_missing.push(req.path.to_string()),
            Some(record) => {
                let actual = sha256_file(&path)?;
                if !actual.eq_ignore_ascii_case(&record.sha256) {
                    report.hash_mismatches.push(req.path.to_string());
                }
            }
        }
    }

    let mut on_disk = Vec::new();
    collect_files(root, root, &mut on_disk)?;
    on_disk.sort();
    for rel in &on_disk {
        if !provenance.files.contains_key(rel) {
            report.unrecorded_files.push(rel.clone());
        }
    }
    for rel in provenance.files.keys() {
        if !root.join(rel).is_file() {
            report.dangling_records.push(rel.clone());
        }
    }
    report.dangling_records.sort();
    Ok(report)
}

/// Verify the bundled `assets/` directory against [`REQUIRED_ASSETS`].
pub fn verify_bundled_assets() -> io::Result<AssetReport> {
    verify_assets(&bundled_assets_dir(), REQUIRED_ASSETS)
}

/// Build a provenance record with a freshly computed hash (for asset tooling/tests).
pub fn make_record(
    path: &Path,
    author: &str,
    source: &str,
    license: &str,
    created: &str,
) -> io::Result<AssetRecord> {
    Ok(AssetRecord {
        author: author.to_string(),
        source: source.to_string(),
        license: license.to_string(),
        created: created.to_string(),
        sha256: sha256_file(path)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_root() -> PathBuf {
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "islet-assets-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn record_for(path: &Path) -> AssetRecord {
        AssetRecord {
            author: "Test".into(),
            source: "original".into(),
            license: "proprietary".into(),
            created: "2026-06-01".into(),
            sha256: sha256_file(path).unwrap(),
        }
    }

    #[test]
    fn sha256_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn complete_tree_passes() {
        let root = temp_root();
        fs::create_dir_all(root.join("brand")).unwrap();
        fs::write(root.join("brand/app-icon.png"), b"icon-bytes").unwrap();
        let reqs = &[AssetRequirement {
            path: "brand/app-icon.png",
            kind: "brand",
        }];
        let mut prov = Provenance::default();
        prov.files.insert(
            "brand/app-icon.png".into(),
            record_for(&root.join("brand/app-icon.png")),
        );
        fs::write(
            root.join(PROVENANCE_FILE),
            serde_json::to_vec_pretty(&prov).unwrap(),
        )
        .unwrap();
        let report = verify_assets(&root, reqs).unwrap();
        assert!(report.is_ok(), "{report:?}");
        assert_eq!(report.checked, 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reports_missing_tampered_unrecorded_and_dangling() {
        let root = temp_root();
        fs::create_dir_all(root.join("sunrise")).unwrap();
        fs::write(root.join("sunrise/palm-1.png"), b"one").unwrap();
        fs::write(root.join("sunrise/extra.png"), b"extra").unwrap();
        let reqs = &[
            AssetRequirement {
                path: "sunrise/palm-1.png",
                kind: "palm",
            },
            AssetRequirement {
                path: "sunrise/palm-2.png",
                kind: "palm",
            },
        ];
        let mut prov = Provenance::default();
        let mut bad = record_for(&root.join("sunrise/palm-1.png"));
        bad.sha256 = "0".repeat(64);
        prov.files.insert("sunrise/palm-1.png".into(), bad);
        prov.files.insert(
            "ghost.png".into(),
            AssetRecord {
                author: "X".into(),
                source: "original".into(),
                license: "x".into(),
                created: "2026-01-01".into(),
                sha256: "1".repeat(64),
            },
        );
        fs::write(
            root.join(PROVENANCE_FILE),
            serde_json::to_vec_pretty(&prov).unwrap(),
        )
        .unwrap();
        let report = verify_assets(&root, reqs).unwrap();
        assert!(!report.is_ok());
        assert_eq!(report.missing_required, vec!["sunrise/palm-2.png"]);
        assert_eq!(report.hash_mismatches, vec!["sunrise/palm-1.png"]);
        assert_eq!(report.unrecorded_files, vec!["sunrise/extra.png"]);
        assert_eq!(report.dangling_records, vec!["ghost.png"]);
        assert!(report.provenance_missing.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_provenance_marks_required_files() {
        let root = temp_root();
        fs::create_dir_all(root.join("brand")).unwrap();
        fs::write(root.join("brand/app-icon.png"), b"x").unwrap();
        let reqs = &[AssetRequirement {
            path: "brand/app-icon.png",
            kind: "brand",
        }];
        let report = verify_assets(&root, reqs).unwrap();
        assert_eq!(report.provenance_missing, vec!["brand/app-icon.png"]);
        assert_eq!(report.unrecorded_files, vec!["brand/app-icon.png"]);
        assert!(!report.is_ok());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn invalid_provenance_is_an_error() {
        let root = temp_root();
        fs::write(root.join(PROVENANCE_FILE), b"not json").unwrap();
        assert!(verify_assets(&root, &[]).is_err());
        fs::write(
            root.join(PROVENANCE_FILE),
            br#"{"version": 9, "files": {}}"#,
        )
        .unwrap();
        assert!(verify_assets(&root, &[]).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn required_asset_list_is_unique_and_covers_themes() {
        let mut paths: Vec<&str> = REQUIRED_ASSETS.iter().map(|r| r.path).collect();
        let total = paths.len();
        paths.sort_unstable();
        paths.dedup();
        assert_eq!(paths.len(), total);
        assert!(REQUIRED_ASSETS
            .iter()
            .any(|r| r.path == "greenfield/cat.png"));
        assert!(REQUIRED_ASSETS
            .iter()
            .any(|r| r.path == "thumbs/sunrise.png"));
    }
}
