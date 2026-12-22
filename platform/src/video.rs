use dock::{
    Result,
    protocol::{self, Packet},
};
use std::{
    io::Read,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
};

type Frame = Result<[Vec<u8>; 6]>;
pub(super) struct Player {
    child: Child,
    latest: Arc<Mutex<Option<Frame>>>,
    mask: [bool; 6],
}
impl Player {
    pub(super) fn start(path: &str, mask: [bool; 6], gap: Option<dock::VideoGap>) -> Result<Self> {
        let (gap_x, gap_y) = gap.map_or((0, 0), |gap| (gap.horizontal, gap.vertical));
        if gap_x > 64 || gap_y > 64 {
            return Err("動画の隙間補正が範囲外です".into());
        }
        let width = 192 + 2 * usize::from(gap_x);
        let height = 128 + usize::from(gap_y);
        let filter = format!(
            "fps=15,format=rgb24,scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:black"
        );
        let mut command = Command::new("ffmpeg");
        command
            .args([
                "-nostdin",
                "-hide_banner",
                "-loglevel",
                "error",
                "-protocol_whitelist",
                "file,pipe",
                "-re",
                "-stream_loop",
                "-1",
                "-i",
            ])
            .arg(path)
            .args([
                "-an", "-sn", "-dn", "-vf", &filter, "-pix_fmt", "rgb24", "-f", "rawvideo",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command
            .spawn()
            .map_err(|e| format!("FFmpeg を起動できません: {e}"))?;
        let mut stdout = child.stdout.take().ok_or("FFmpeg の出力を開けません")?;
        let latest = Arc::new(Mutex::new(None));
        let output = Arc::clone(&latest);
        thread::spawn(move || {
            let mut raw = vec![0; width * height * 3];
            loop {
                let result = match stdout.read_exact(&mut raw) {
                    Ok(()) => protocol::video_tiles(&raw, gap_x, gap_y),
                    Err(_) => {
                        Err("動画を読み取れません。ファイルと FFmpeg を確認してください".into())
                    }
                };
                let failed = result.is_err();
                if let Ok(mut frame) = output.lock() {
                    *frame = Some(result);
                } else {
                    break;
                }
                if failed {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            latest,
            mask,
        })
    }
    pub(super) fn update(&self) -> Result<Vec<Packet>> {
        let Some(frame) = self.latest.lock().map_err(dock::err)?.take() else {
            return Ok(Vec::new());
        };
        let tiles = frame?;
        let mut result = Vec::new();
        let mut finish = None;
        for (i, tile) in tiles.iter().enumerate() {
            if self.mask[i] {
                let mut packets = protocol::plugin_frame(i, tile)?;
                finish = packets.pop();
                result.extend(packets);
            }
        }
        if let Some(packet) = finish {
            result.push(packet);
        }
        Ok(result)
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    #[ignore = "requires FFmpeg on PATH"]
    fn decodes_video_and_respects_mask() {
        let path =
            std::env::temp_dir().join(format!("mikandock-video-test-{}.mkv", std::process::id()));
        let status = Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=192x128:rate=15",
                "-t",
                "1",
                "-c:v",
                "ffv1",
                "-y",
            ])
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success());
        let canonical = std::fs::canonicalize(&path).unwrap();
        let player = Player::start(
            canonical.to_str().unwrap(),
            [true, false, false, false, false, false],
            Some(dock::VideoGap {
                horizontal: 9,
                vertical: 7,
            }),
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut frames = Vec::new();
        while frames.is_empty() && Instant::now() < deadline {
            frames = player.update().unwrap();
            thread::sleep(Duration::from_millis(20));
        }
        assert!(!frames.is_empty(), "no video frames received");
        assert_eq!(&frames[0][1..9], b"CRT\0\0BAT");
        assert_eq!(frames[0][13], 1);
        assert_eq!(&frames.last().unwrap()[1..9], b"CRT\0\0STP");
        drop(player);
        std::fs::remove_file(path).unwrap();
    }
}
