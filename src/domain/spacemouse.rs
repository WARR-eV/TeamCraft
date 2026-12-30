//! The settings of a 3D mouse (6-axis controller) in the 3D viewer, as the
//! account keeps them (#380). `shared/js/space-mouse.js` (`normalize`) reads the
//! same JSON and names the axes in the same order.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// The six axes, in the order of the viewer's table: move right, move up, zoom,
/// tilt, turn, roll.
pub const SPACE_MOUSE_AXES: [&str; 6] = ["right", "up", "zoom", "tilt", "turn", "roll"];

/// What the view turns around.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpaceMouseOrbit {
    /// The centre of the view.
    #[default]
    View,
    /// The point of the model in the middle of the view.
    Model,
}

/// Speeds are percentages from 10 to 400.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SpaceMouseSettings {
    pub enabled: bool,
    pub speed: u16,
    pub orbit: SpaceMouseOrbit,
    pub stop_at_model: bool,
    pub invert: [bool; 6],
    pub axis_speed: [u16; 6],
}

impl Default for SpaceMouseSettings {
    fn default() -> Self {
        SpaceMouseSettings {
            enabled: true,
            speed: 100,
            orbit: SpaceMouseOrbit::View,
            stop_at_model: false,
            invert: [false; 6],
            axis_speed: [100; 6],
        }
    }
}

fn percent(text: Option<&String>) -> u16 {
    text.and_then(|t| t.trim().parse::<u16>().ok())
        .map_or(100, |n| n.clamp(10, 400))
}

impl SpaceMouseSettings {
    /// What the account stored; nothing or something unreadable = the defaults.
    pub fn from_stored(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }

    /// The fields of the account page's form: a checkbox that is not sent is
    /// off, a speed that is no number is 100 %.
    pub fn from_form(form: &HashMap<String, String>) -> Self {
        SpaceMouseSettings {
            enabled: form.contains_key("enabled"),
            speed: percent(form.get("speed")),
            orbit: if form.get("orbit").is_some_and(|o| o == "model") {
                SpaceMouseOrbit::Model
            } else {
                SpaceMouseOrbit::View
            },
            stop_at_model: form.contains_key("stop_at_model"),
            invert: std::array::from_fn(|i| {
                form.contains_key(&format!("invert_{}", SPACE_MOUSE_AXES[i]))
            }),
            axis_speed: std::array::from_fn(|i| {
                percent(form.get(&format!("speed_{}", SPACE_MOUSE_AXES[i])))
            }),
        }
    }

    /// The JSON stored and handed to the viewer.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_stored_and_nonsense_give_the_defaults() {
        for text in ["", "no json", "[1]"] {
            assert_eq!(
                SpaceMouseSettings::from_stored(text),
                SpaceMouseSettings::default(),
                "{text}"
            );
        }
    }

    #[test]
    fn the_form_is_read_and_comes_back_from_the_json() {
        let form: HashMap<String, String> = [
            ("speed", "9999"),
            ("orbit", "model"),
            ("stop_at_model", "on"),
            ("invert_zoom", "on"),
            ("speed_roll", "1"),
            ("speed_up", "x"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let settings = SpaceMouseSettings::from_form(&form);
        assert!(!settings.enabled, "an unchecked box is not sent");
        assert_eq!(settings.speed, 400);
        assert_eq!(settings.orbit, SpaceMouseOrbit::Model);
        assert!(settings.stop_at_model);
        assert_eq!(settings.invert, [false, false, true, false, false, false]);
        assert_eq!(settings.axis_speed, [100, 100, 100, 100, 100, 10]);
        let json = settings.to_json();
        assert!(json.contains("\"axisSpeed\"") && json.contains("\"stopAtModel\":true"));
        assert_eq!(SpaceMouseSettings::from_stored(&json), settings);
    }
}
