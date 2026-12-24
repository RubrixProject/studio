//! The panels around the world. Each one gets the open project and what belongs to the program, draws itself into its
//! place, and asks for changes the same way as everybody else.

pub mod bar;
pub mod drawer;
pub mod explorer;
pub mod game;
pub mod library;
pub mod menus;
pub mod palette;
pub mod properties;
pub mod sheets;
pub mod start;

use crate::look::Icon;
use authoring::Node;

/// The sign of an object: what it mostly is.
pub fn icon_of(node: &Node) -> Icon {
    let parts = &node.parts;
    if node.prefab.is_some() {
        Icon::Instance
    } else if parts.camera.is_some() {
        Icon::Camera
    } else if let Some(visual) = &parts.visual {
        if visual.mesh.is_some() { Icon::Model } else { crate::stage::shape_icon(visual.shape) }
    } else if parts.lamp.is_some() {
        Icon::Lamp
    } else if parts.body.is_some() {
        Icon::Solid
    } else {
        Icon::Group
    }
}

/// `1 object`, `2,166 objects`.
pub fn count(n: usize, one: &str, many: &str) -> String {
    let digits = n.to_string();
    let mut text = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    format!("{text} {}", if n == 1 { one } else { many }).trim_end().into()
}
