//! Rubrix Studio. `rubrix-studio [PROJECT]` opens a project, and without one the list of them.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use gpu::Backend;
use std::path::PathBuf;
use std::process::ExitCode;
use studio::prefs::Prefs;
use studio::shell::{self, Begin};

const HELP: &str = "Rubrix Studio

  rubrix-studio [PROJECT] [OPTIONS]

  PROJECT              folder of a project to open
  --backend NAME       dx12, vulkan or warp (the processor draws), instead of whichever works
  --settings FOLDER    keep the settings there instead of in the profile of the user
  --away WxH --frames N
                       for tests: a window that nobody sees, for so many pictures";

fn read(mut words: impl Iterator<Item = String>) -> Result<Option<Begin>, String> {
    let mut begin = Begin { folder: Prefs::folder(), ..Begin::default() };
    let (mut size, mut frames) = (None, 60);
    while let Some(word) = words.next() {
        let mut next = || words.next().ok_or(format!("{word} needs a value"));
        match word.as_str() {
            "--help" | "-h" => return Ok(None),
            "--backend" => {
                begin.backend = Some(match next()?.as_str() {
                    "dx12" => Backend::Dx12,
                    "vulkan" => Backend::Vulkan,
                    "warp" => Backend::Warp,
                    other => return Err(format!("nobody knows the backend {other}. There are dx12, vulkan and warp")),
                });
            }
            "--settings" => begin.folder = Some(PathBuf::from(next()?)),
            "--away" => {
                let text = next()?;
                let (width, height) = text.split_once('x').ok_or("a size looks like 1280x720")?;
                let side = |v: &str| v.parse::<u32>().map_err(|_| "a size looks like 1280x720".to_owned());
                size = Some((side(width)?, side(height)?));
            }
            "--frames" => frames = next()?.parse().map_err(|_| "--frames needs a number")?,
            other if other.starts_with('-') => return Err(format!("nobody knows {other}. See --help")),
            _ => begin.project = Some(PathBuf::from(word)),
        }
    }
    begin.away = size.map(|size| (size, frames));
    Ok(Some(begin))
}

fn main() -> ExitCode {
    let begin = match read(std::env::args().skip(1)) {
        Ok(Some(begin)) => begin,
        Ok(None) => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Err(why) => {
            shell::give_up(&why, false);
            return ExitCode::from(2);
        }
    };
    let seen = begin.away.is_none();
    match shell::run(begin) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            shell::give_up(&why, seen);
            ExitCode::FAILURE
        }
    }
}
