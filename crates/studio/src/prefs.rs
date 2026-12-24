//! How somebody likes Studio. It belongs to this person on this computer, and to no project.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// Light letters on dark ground.
    pub ink: bool,
    /// Everything larger or smaller, on top of what the display is set to.
    pub zoom: f32,
    pub left: Side,
    pub right: Side,
    pub drawer: Side,
    /// Which part of the left side belongs to the explorer.
    pub split: f32,
    pub snap: bool,
    /// Steps in metres and in degrees.
    pub step: f32,
    pub angle: f32,
    /// Handles along the axes of the thing instead of those of the world.
    pub own_axes: bool,
    pub grid: bool,
    pub signs: bool,
    pub solids: bool,
    /// Metres in a second, for flying.
    pub speed: f32,
    /// The latest one comes first.
    pub recent: Vec<Recent>,
    /// Where the window was: x, y, width, height, and whether it filled the screen.
    pub window: Option<(i32, i32, u32, u32, bool)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Side {
    pub open: bool,
    pub size: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recent {
    pub path: PathBuf,
    pub name: String,
    /// Seconds since 1970.
    pub seen: u64,
}

pub const STEPS: [f32; 8] = [0.05, 0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0];
pub const ANGLES: [f32; 7] = [1.0, 5.0, 10.0, 15.0, 30.0, 45.0, 90.0];
pub const ZOOMS: [f32; 8] = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];
const MOST_RECENT: usize = 12;

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs {
            ink: true,
            zoom: 1.0,
            left: Side { open: true, size: 264.0 },
            right: Side { open: true, size: 296.0 },
            drawer: Side { open: false, size: 190.0 },
            split: 0.56,
            snap: true,
            step: 0.5,
            angle: 15.0,
            own_axes: false,
            grid: true,
            signs: true,
            solids: false,
            speed: 9.0,
            recent: Vec::new(),
            window: None,
        }
    }
}

impl Prefs {
    /// The folder where this person keeps such things.
    pub fn folder() -> Option<PathBuf> {
        let base = if cfg!(windows) { std::env::var_os("APPDATA") } else { std::env::var_os("XDG_CONFIG_HOME") };
        base.map(|base| Path::new(&base).join("Rubrix Studio"))
    }

    /// Whatever cannot be read is as if somebody starts for the first time.
    pub fn load(folder: Option<&Path>) -> Prefs {
        let text = folder.and_then(|f| std::fs::read(f.join("settings.json")).ok());
        let mut prefs: Prefs = text.and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default();
        let fair = |v: &mut f32, least: f32, most: f32, usual: f32| {
            *v = if v.is_finite() { v.clamp(least, most) } else { usual };
        };
        fair(&mut prefs.zoom, 0.6, 3.0, 1.0);
        fair(&mut prefs.split, 0.1, 0.9, 0.56);
        fair(&mut prefs.step, 0.001, 1000.0, 0.5);
        fair(&mut prefs.angle, 0.1, 90.0, 15.0);
        fair(&mut prefs.speed, 0.1, 500.0, 9.0);
        for side in [&mut prefs.left, &mut prefs.right, &mut prefs.drawer] {
            fair(&mut side.size, 60.0, 2000.0, 264.0);
        }
        prefs.recent.truncate(MOST_RECENT);
        prefs
    }

    pub fn save(&self, folder: Option<&Path>) -> std::io::Result<()> {
        let Some(folder) = folder else { return Ok(()) };
        std::fs::create_dir_all(folder)?;
        let text = serde_json::to_vec_pretty(self)?;
        // Another Studio may read it at this moment.
        let fresh = folder.join("settings.new");
        std::fs::write(&fresh, text)?;
        std::fs::rename(fresh, folder.join("settings.json"))
    }

    pub fn opened(&mut self, path: &Path, name: &str) {
        self.recent.retain(|r| r.path != path);
        let seen = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        self.recent.insert(0, Recent { path: path.into(), name: name.into(), seen });
        self.recent.truncate(MOST_RECENT);
    }

    /// The next step up or down in a list.
    pub fn next(all: &[f32], now: f32, up: bool) -> f32 {
        let found =
            if up { all.iter().find(|v| **v > now * 1.001) } else { all.iter().rev().find(|v| **v < now * 0.999) };
        found.copied().unwrap_or(now)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_and_broken_ones_do_no_harm() {
        let folder = std::env::temp_dir().join(format!("rubrix-prefs-{}", std::process::id()));
        let mut prefs = Prefs { ink: false, zoom: 1.25, ..Prefs::default() };
        for n in 0..20 {
            prefs.opened(Path::new(&format!("project {}", n % 15)), "A");
        }
        assert_eq!((prefs.recent.len(), prefs.recent[0].path.to_str()), (MOST_RECENT, Some("project 4")));
        prefs.save(Some(&folder)).unwrap();
        assert_eq!(Prefs::load(Some(&folder)), prefs);
        std::fs::write(folder.join("settings.json"), r#"{"zoom": 1e9, "step": -4, "unknown": 1}"#).unwrap();
        let odd = Prefs::load(Some(&folder));
        assert_eq!((odd.zoom, odd.step, odd.ink), (3.0, 0.001, true));
        std::fs::write(folder.join("settings.json"), "no").unwrap();
        assert_eq!(Prefs::load(Some(&folder)), Prefs::default());
        std::fs::remove_dir_all(folder).unwrap();
        assert_eq!(Prefs::next(&STEPS, 0.5, true), 1.0);
        assert_eq!(Prefs::next(&STEPS, 0.3, false), 0.25);
        assert_eq!(Prefs::next(&STEPS, 10.0, true), 10.0);
    }
}
