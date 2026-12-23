//! The five crack sounds, played through Windows' own MP3 player.

use super::wide;
use std::ptr::null_mut;
use windows_sys::Win32::Media::Multimedia::mciSendStringW;

const SOUNDS: [&[u8]; 5] = [
    include_bytes!("../../../sounds/A.mp3"),
    include_bytes!("../../../sounds/B.mp3"),
    include_bytes!("../../../sounds/C.mp3"),
    include_bytes!("../../../sounds/D.mp3"),
    include_bytes!("../../../sounds/E.mp3"),
];

fn mci(command: &str) -> bool {
    // SAFETY: the command is NUL-terminated and no reply buffer is requested.
    unsafe { mciSendStringW(wide(command).as_ptr(), null_mut(), 0, null_mut()) == 0 }
}

#[derive(Default)]
pub struct Sounds {
    loaded: Vec<usize>,
    opened: bool,
}

impl Sounds {
    /// Opened on first use, so an idle whip costs nothing.
    pub fn load(&mut self) {
        if self.opened {
            return;
        }
        self.opened = true;
        let dir = std::env::temp_dir().join("openwhip-sounds");
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        for (i, bytes) in SOUNDS.iter().enumerate() {
            let file = dir.join(format!("{i}.mp3"));
            if std::fs::metadata(&file).map(|m| m.len()).ok() != Some(bytes.len() as u64)
                && std::fs::write(&file, bytes).is_err()
            {
                continue;
            }
            if mci(&format!("open \"{}\" type mpegvideo alias whip{i}", file.display())) {
                self.loaded.push(i);
            }
        }
    }

    pub fn count(&self) -> usize {
        self.loaded.len()
    }

    pub fn play(&mut self, roll: u64, volume: f64) {
        self.load();
        if self.loaded.is_empty() {
            return;
        }
        let i = self.loaded[(roll % self.loaded.len() as u64) as usize];
        mci(&format!("setaudio whip{i} volume to {}", (volume * 1000.0) as u32));
        mci(&format!("play whip{i} from 0"));
    }
}
