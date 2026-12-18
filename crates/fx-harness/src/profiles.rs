//! Loads named cost profiles from a small JSON file. The file format is documented in LIMITS.md.

use anyhow::{Context, Result};
use fx_core::profile::{CostProfile, parse_profiles_json};
use std::collections::BTreeMap;
use std::path::Path;

pub fn load_profiles_file(path: &Path) -> Result<BTreeMap<String, CostProfile>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("cannot read profiles {}", path.display()))?;
    parse_profiles_json(&text).map_err(anyhow::Error::msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fx_core::types::{Dir, pair_spec};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static FILE_SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_file(tag: &str, contents: &str) -> PathBuf {
        let seq = FILE_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "fxh-profile-{}-{seq}-{tag}.json",
            std::process::id()
        ));
        std::fs::write(&path, contents).unwrap();
        path
    }

    fn remove(path: &Path) {
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_good_profile_file_loads_all_fields() {
        let text = r#"{
            "profiles": {
                "sample_broker": {
                    "slippage_pips": 0.45,
                    "swap_enabled": true,
                    "pairs": {
                        "EURUSD": {
                            "spread_pips": 1.4,
                            "sessions": {
                                "asia": 1.9,
                                "london": 1.2,
                                "new_york": 1.5
                            },
                            "swap_long_usd": -8.25,
                            "swap_short_usd": 4.1
                        }
                    }
                }
            }
        }"#;
        let path = temp_file("good", text);
        let loaded = load_profiles_file(&path);
        remove(&path);
        let profiles = loaded.unwrap();
        let profile = profiles.get("sample_broker").unwrap();
        assert_eq!(profile.slippage_pips, 0.45);
        assert!(profile.swap_enabled);
        let spec = pair_spec("EURUSD").unwrap();
        assert_eq!(profile.spread_pips(&spec), 1.4);
        assert_eq!(profile.spread_pips_at(&spec, 2 * 3_600), 1.9);
        assert_eq!(profile.swap_per_lot("EURUSD", Dir::Bull), -8.25);
        assert_eq!(profile.swap_per_lot("EURUSD", Dir::Bear), 4.1);
    }

    #[test]
    fn malformed_profile_files_are_rejected() {
        let cases = [
            ("json", "{not json"),
            ("empty", r#"{"profiles": {}}"#),
            (
                "unknown_field",
                r#"{"profiles": {"x": {"slippage_pips": 0.3, "pairs": {}, "extra": 1}}}"#,
            ),
            (
                "unknown_session",
                r#"{"profiles": {"x": {"slippage_pips": 0.3, "pairs": {"EURUSD": {"spread_pips": 1.0, "sessions": {"tokyo": 1.0}, "swap_long_usd": 0.0, "swap_short_usd": 0.0}}}}}"#,
            ),
            (
                "negative_spread",
                r#"{"profiles": {"x": {"slippage_pips": 0.3, "pairs": {"EURUSD": {"spread_pips": -1.0, "swap_long_usd": 0.0, "swap_short_usd": 0.0}}}}}"#,
            ),
            (
                "missing_swap",
                r#"{"profiles": {"x": {"slippage_pips": 0.3, "pairs": {"EURUSD": {"spread_pips": 1.0, "swap_long_usd": 0.0}}}}}"#,
            ),
        ];
        for (tag, text) in cases {
            let path = temp_file(tag, text);
            let result = load_profiles_file(&path);
            remove(&path);
            assert!(result.is_err(), "accepted {tag}");
        }
    }

    #[test]
    fn a_missing_profile_file_is_reported() {
        let path = std::env::temp_dir().join(format!(
            "fxh-profile-{}-missing-none.json",
            std::process::id()
        ));
        remove(&path);
        assert!(load_profiles_file(&path).is_err());
    }
}
