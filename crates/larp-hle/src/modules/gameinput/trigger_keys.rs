//! Precision trigger keys, `LARP_TRIGGER_KEYS`: keyboard keys that hold a
//! trigger part of the way down, for pads whose triggers are only on or off
//! (a Switch Pro's ZL / ZR).
//!
//! ```text
//! LARP_TRIGGER_KEYS=lt:NUM1=0.25,NUM2=0.5,NUM3=0.75
//! LARP_TRIGGER_KEYS=lt:NUM1=0.25,NUM2=0.5;rt:NUM7=0.3
//! ```
//!
//! Groups are split by `;`, each `<lt|rt>:` then `<key>=<level>` pairs split
//! by `,`; keys are named as in `controls.ini`, levels are 0 to 1. While a
//! key is held its trigger is at least that level on every pad, read apart
//! from the keyboard-as-pad mapping, so it works while the pad is in use; the
//! pad's own trigger wins when it is further down, and with several keys held
//! the highest level wins. Off when unset; a bad value turns it off and says
//! why in the log.

use std::sync::OnceLock;

use super::{KeyState, PadState, mouse};

#[derive(Debug, Default, PartialEq)]
pub(super) struct TriggerKeys {
    left: Vec<(u8, f32)>,
    right: Vec<(u8, f32)>,
}

impl TriggerKeys {
    fn parse(spec: &str) -> Result<Self, String> {
        let mut out = Self::default();
        for group in spec.split(';').map(str::trim).filter(|g| !g.is_empty()) {
            let (side, pairs) = group
                .split_once(':')
                .ok_or_else(|| format!("`{group}`: expected `lt:` or `rt:` before the keys"))?;
            let list = match side.trim().to_ascii_lowercase().as_str() {
                "lt" | "left" | "zl" | "l2" => &mut out.left,
                "rt" | "right" | "zr" | "r2" => &mut out.right,
                other => return Err(format!("`{other}`: not a trigger (lt or rt)")),
            };
            for pair in pairs.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                let (key, level) =
                    pair.split_once('=').ok_or_else(|| format!("`{pair}`: expected <key>=<level>"))?;
                let vk = mouse::parse_vk(key).ok_or_else(|| format!("`{key}`: not a key name"))?;
                let level: f32 =
                    level.trim().parse().map_err(|_| format!("`{level}`: not a number"))?;
                if !(0.0..=1.0).contains(&level) {
                    return Err(format!("`{level}`: levels go from 0 to 1"));
                }
                list.push((vk, level));
            }
        }
        if out.left.is_empty() && out.right.is_empty() {
            return Err("no keys given".to_owned());
        }
        Ok(out)
    }

    fn level(list: &[(u8, f32)], keys: &[KeyState]) -> f32 {
        list.iter()
            .filter(|(vk, _)| keys.iter().any(|k| k.virtual_key == *vk))
            .fold(0.0, |most, &(_, level)| f32::max(most, level))
    }

    /// The (left, right) levels the held `keys` ask for, 0 for none.
    fn levels(&self, keys: &[KeyState]) -> (f32, f32) {
        (Self::level(&self.left, keys), Self::level(&self.right, keys))
    }
}

fn config() -> Option<&'static TriggerKeys> {
    static CONFIG: OnceLock<Option<TriggerKeys>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let spec = std::env::var("LARP_TRIGGER_KEYS").ok()?;
            match TriggerKeys::parse(&spec) {
                Ok(keys) => {
                    tracing::info!(?keys, "input: precision trigger keys (LARP_TRIGGER_KEYS)");
                    Some(keys)
                }
                Err(why) => {
                    tracing::warn!("input: LARP_TRIGGER_KEYS ignored: {why}");
                    None
                }
            }
        })
        .as_ref()
}

/// The (left, right) trigger levels the held keys ask for, 0 when off.
pub(super) fn levels(keys: &[KeyState]) -> (f32, f32) {
    config().map_or((0.0, 0.0), |c| c.levels(keys))
}

/// `pad` with its triggers raised to at least `levels`.
pub(super) fn apply(pad: PadState, (left, right): (f32, f32)) -> PadState {
    PadState {
        left_trigger: pad.left_trigger.max(left),
        right_trigger: pad.right_trigger.max(right),
        ..pad
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(vks: &[u8]) -> Vec<KeyState> {
        vks.iter()
            .map(|&virtual_key| KeyState { scan_code: 0, code_point: 0, virtual_key, dead_key: false })
            .collect()
    }

    #[test]
    fn parses_groups_and_key_names() {
        let k = TriggerKeys::parse("lt:NUM1=0.25, Num2=0.5,num3=0.75; rt: X=1").unwrap();
        assert_eq!(k.left, [(0x61, 0.25), (0x62, 0.5), (0x63, 0.75)]);
        assert_eq!(k.right, [(b'X', 1.0)]);
    }

    #[test]
    fn refuses_bad_specs() {
        for bad in ["", "NUM1=0.5", "lb:NUM1=0.5", "lt:NUM1", "lt:NOPE=0.5", "lt:NUM1=1.5", "lt:NUM1=half"] {
            assert!(TriggerKeys::parse(bad).is_err(), "{bad:?} should be refused");
        }
    }

    #[test]
    fn highest_held_level_wins_and_the_pad_wins_when_further_down() {
        let k = TriggerKeys::parse("lt:NUM1=0.25,NUM2=0.5,NUM3=0.75").unwrap();
        assert_eq!(k.levels(&held(&[])), (0.0, 0.0));
        assert_eq!(k.levels(&held(&[0x62])), (0.5, 0.0));
        assert_eq!(k.levels(&held(&[0x63, 0x61])), (0.75, 0.0));

        let pad = PadState { right_trigger: 1.0, ..Default::default() };
        let out = apply(pad, k.levels(&held(&[0x61])));
        assert_eq!((out.left_trigger, out.right_trigger), (0.25, 1.0));
        let full = PadState { left_trigger: 1.0, ..Default::default() };
        assert_eq!(apply(full, (0.25, 0.0)).left_trigger, 1.0);
    }
}
