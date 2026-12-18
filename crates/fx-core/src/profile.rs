//! Named cost profiles: spread, slippage and swap assumptions. The built-in `default` profile
//! holds the numbers the app shipped with. Loaded profiles are data, not a claim of accuracy.

use crate::types::{Dir, PAIRS, PairSpec, pair_spec};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const DEFAULT_PROFILE_NAME: &str = "default";
const DEFAULT_SLIPPAGE_PIPS: f64 = 0.3;
const DEFAULT_SWAP_LONG_USD: f64 = -1.0;
const DEFAULT_SWAP_SHORT_USD: f64 = -1.0;
const SECS_PER_DAY: i64 = 86_400;
const SECS_PER_HOUR: i64 = 3_600;
const LONDON_OPEN_HOUR: i64 = 7;
const NEW_YORK_OPEN_HOUR: i64 = 13;
const OFF_HOURS_OPEN_HOUR: i64 = 21;

/// Fixed UTC buckets used when a pair gives session spreads. No daylight-saving rules apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Asia,
    London,
    NewYork,
    OffHours,
}

impl Session {
    pub fn at(ts: i64) -> Self {
        let hour = ts.rem_euclid(SECS_PER_DAY) / SECS_PER_HOUR;
        if hour < LONDON_OPEN_HOUR {
            Session::Asia
        } else if hour < NEW_YORK_OPEN_HOUR {
            Session::London
        } else if hour < OFF_HOURS_OPEN_HOUR {
            Session::NewYork
        } else {
            Session::OffHours
        }
    }
}

/// Optional spread overrides in pips for each session.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SessionSpreads {
    pub asia: Option<f64>,
    pub london: Option<f64>,
    pub new_york: Option<f64>,
    pub off_hours: Option<f64>,
}

impl SessionSpreads {
    fn for_session(&self, session: Session) -> Option<f64> {
        match session {
            Session::Asia => self.asia,
            Session::London => self.london,
            Session::NewYork => self.new_york,
            Session::OffHours => self.off_hours,
        }
    }
}

/// Costs for one pair. Swaps are USD per standard lot per night, long and short separately.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairCost {
    pub spread_pips: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sessions: Option<SessionSpreads>,
    pub swap_long_usd: f64,
    pub swap_short_usd: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CostProfile {
    pub slippage_pips: f64,
    #[serde(default = "default_swap_enabled")]
    pub swap_enabled: bool,
    pub pairs: BTreeMap<String, PairCost>,
}

fn default_swap_enabled() -> bool {
    true
}

fn default_swap_per_lot(pair: &str) -> (f64, f64) {
    match pair {
        "EURUSD" => (-6.5, 3.5),
        "GBPUSD" => (-3.0, -1.0),
        "USDJPY" => (8.0, -12.0),
        "USDCHF" => (4.0, -8.0),
        "AUDUSD" => (-2.0, -1.0),
        "USDCAD" => (2.0, -5.0),
        "NZDUSD" => (-1.5, -2.0),
        _ => (DEFAULT_SWAP_LONG_USD, DEFAULT_SWAP_SHORT_USD),
    }
}

impl Default for CostProfile {
    fn default() -> Self {
        let pairs = PAIRS
            .iter()
            .map(|spec| {
                let (long, short) = default_swap_per_lot(spec.name);
                let cost = PairCost {
                    spread_pips: spec.default_spread_pips,
                    sessions: None,
                    swap_long_usd: long,
                    swap_short_usd: short,
                };
                (spec.name.to_string(), cost)
            })
            .collect();
        Self {
            slippage_pips: DEFAULT_SLIPPAGE_PIPS,
            swap_enabled: true,
            pairs,
        }
    }
}

impl CostProfile {
    /// Base spread for a pair, ignoring session overrides.
    pub fn spread_pips(&self, spec: &PairSpec) -> f64 {
        self.pairs
            .get(spec.name)
            .map_or(spec.default_spread_pips, |p| p.spread_pips)
    }

    /// Spread for a pair at a timestamp, using a session override when the profile has one.
    pub fn spread_pips_at(&self, spec: &PairSpec, ts: i64) -> f64 {
        let Some(pair) = self.pairs.get(spec.name) else {
            return spec.default_spread_pips;
        };
        pair.sessions
            .as_ref()
            .and_then(|s| s.for_session(Session::at(ts)))
            .unwrap_or(pair.spread_pips)
    }

    /// Swap in USD per standard lot per night for `dir`.
    pub fn swap_per_lot(&self, pair: &str, dir: Dir) -> f64 {
        let (long, short) = self.pairs.get(pair).map_or_else(
            || default_swap_per_lot(pair),
            |p| (p.swap_long_usd, p.swap_short_usd),
        );
        match dir {
            Dir::Bull => long,
            Dir::Bear => short,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileFile {
    profiles: BTreeMap<String, CostProfile>,
}

/// Parses a JSON profile file of the shape `{"profiles": {"name": {...}, ...}}`.
pub fn parse_profiles_json(text: &str) -> Result<BTreeMap<String, CostProfile>, String> {
    let file: ProfileFile =
        serde_json::from_str(text).map_err(|e| format!("invalid profile file: {e}"))?;
    if file.profiles.is_empty() {
        return Err("profile file has no profiles".into());
    }
    let mut out = BTreeMap::new();
    for (name, profile) in file.profiles {
        validate_profile_name(&name)?;
        let validated = validate_profile(&name, &profile)?;
        out.insert(name, validated);
    }
    Ok(out)
}

fn validate_profile_name(name: &str) -> Result<(), String> {
    let valid = !name.trim().is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    if valid {
        Ok(())
    } else {
        Err(format!(
            "profile name {name:?} must use letters, numbers, _, - or ."
        ))
    }
}

fn validate_profile(name: &str, profile: &CostProfile) -> Result<CostProfile, String> {
    if !profile.slippage_pips.is_finite() || profile.slippage_pips < 0.0 {
        return Err(format!(
            "profile {name}: slippage_pips must be a finite number >= 0"
        ));
    }
    let mut pairs = BTreeMap::new();
    for (raw, cost) in &profile.pairs {
        let spec =
            pair_spec(raw).ok_or_else(|| format!("profile {name}: unsupported pair {raw}"))?;
        if pairs.contains_key(spec.name) {
            return Err(format!("profile {name}: duplicate pair {raw}"));
        }
        validate_pair_cost(name, spec.name, cost)?;
        pairs.insert(spec.name.to_string(), cost.clone());
    }
    Ok(CostProfile {
        slippage_pips: profile.slippage_pips,
        swap_enabled: profile.swap_enabled,
        pairs,
    })
}

fn validate_pair_cost(name: &str, pair: &str, cost: &PairCost) -> Result<(), String> {
    validate_pip_value(name, pair, "spread_pips", cost.spread_pips)?;
    validate_finite(name, pair, "swap_long_usd", cost.swap_long_usd)?;
    validate_finite(name, pair, "swap_short_usd", cost.swap_short_usd)?;
    let Some(sessions) = &cost.sessions else {
        return Ok(());
    };
    let values = [
        ("asia", sessions.asia),
        ("london", sessions.london),
        ("new_york", sessions.new_york),
        ("off_hours", sessions.off_hours),
    ];
    for (label, value) in values {
        if let Some(v) = value {
            validate_pip_value(name, pair, &format!("sessions.{label}"), v)?;
        }
    }
    Ok(())
}

fn validate_pip_value(name: &str, pair: &str, field: &str, value: f64) -> Result<(), String> {
    validate_finite(name, pair, field, value)?;
    if value < 0.0 {
        return Err(format!("profile {name}: {pair} {field} must be >= 0"));
    }
    Ok(())
}

fn validate_finite(name: &str, pair: &str, field: &str, value: f64) -> Result<(), String> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(format!("profile {name}: {pair} {field} must be finite"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eurusd() -> PairSpec {
        pair_spec("EURUSD").unwrap()
    }

    #[test]
    fn default_profile_keeps_the_builtin_numbers() {
        let profile = CostProfile::default();
        assert_eq!(profile.slippage_pips, DEFAULT_SLIPPAGE_PIPS);
        assert!(profile.swap_enabled);
        assert_eq!(profile.spread_pips(&eurusd()), 1.0);
        assert_eq!(profile.spread_pips_at(&eurusd(), 0), 1.0);
        let usdjpy = pair_spec("USDJPY").unwrap();
        assert_eq!(profile.spread_pips(&usdjpy), 1.0);
        assert_eq!(profile.swap_per_lot("EURUSD", Dir::Bull), -6.5);
        assert_eq!(profile.swap_per_lot("EURUSD", Dir::Bear), 3.5);
        assert_eq!(profile.swap_per_lot("USDJPY", Dir::Bull), 8.0);
        assert_eq!(
            profile.swap_per_lot("UNKNOWN", Dir::Bear),
            DEFAULT_SWAP_SHORT_USD
        );
    }

    #[test]
    fn session_spreads_override_the_base_in_fixed_utc_buckets() {
        let profile = CostProfile {
            slippage_pips: 0.0,
            swap_enabled: false,
            pairs: BTreeMap::from([(
                "EURUSD".to_string(),
                PairCost {
                    spread_pips: 1.0,
                    sessions: Some(SessionSpreads {
                        asia: Some(2.0),
                        london: Some(0.8),
                        new_york: Some(1.1),
                        off_hours: None,
                    }),
                    swap_long_usd: 0.0,
                    swap_short_usd: 0.0,
                },
            )]),
        };
        let spec = eurusd();
        assert_eq!(profile.spread_pips_at(&spec, 0), 2.0);
        assert_eq!(
            profile.spread_pips_at(&spec, LONDON_OPEN_HOUR * SECS_PER_HOUR),
            0.8
        );
        assert_eq!(
            profile.spread_pips_at(&spec, NEW_YORK_OPEN_HOUR * SECS_PER_HOUR),
            1.1
        );
        assert_eq!(
            profile.spread_pips_at(&spec, OFF_HOURS_OPEN_HOUR * SECS_PER_HOUR),
            1.0
        );
        assert_eq!(profile.spread_pips_at(&spec, -SECS_PER_HOUR), 1.0);
    }

    #[test]
    fn profile_json_normalises_pairs_and_rejects_bad_input() {
        let good = r#"{
            "profiles": {
                "sample": {
                    "slippage_pips": 0.4,
                    "swap_enabled": false,
                    "pairs": {
                        "eur/usd": {
                            "spread_pips": 1.2,
                            "sessions": {"london": 0.9},
                            "swap_long_usd": -7.0,
                            "swap_short_usd": 2.0
                        }
                    }
                }
            }
        }"#;
        let profiles = parse_profiles_json(good).unwrap();
        let sample = profiles.get("sample").unwrap();
        assert_eq!(sample.slippage_pips, 0.4);
        assert!(!sample.swap_enabled);
        assert_eq!(sample.spread_pips(&eurusd()), 1.2);
        assert_eq!(sample.spread_pips_at(&eurusd(), 8 * SECS_PER_HOUR), 0.9);

        let bad_inputs = [
            "{not json",
            r#"{"profiles": {}}"#,
            r#"{"profiles": {"bad name": {"slippage_pips": 0.3, "pairs": {}}}}"#,
            r#"{"profiles": {"x": {"slippage_pips": -1.0, "pairs": {}}}}"#,
            r#"{"profiles": {"x": {"slippage_pips": 0.3, "pairs": {"NOPE": {"spread_pips": 1.0, "swap_long_usd": 0.0, "swap_short_usd": 0.0}}}}}"#,
            r#"{"profiles": {"x": {"slippage_pips": 0.3, "pairs": {"EURUSD": {"spread_pips": 1.0, "sessions": {"tokyo": 1.0}, "swap_long_usd": 0.0, "swap_short_usd": 0.0}}}}}"#,
            r#"{"profiles": {"x": {"slippage_pips": 0.3, "pairs": {"EURUSD": {"spread_pips": 1.0, "swap_long_usd": 0.0}}}}}"#,
        ];
        for bad in bad_inputs {
            assert!(parse_profiles_json(bad).is_err(), "accepted {bad}");
        }
    }
}
