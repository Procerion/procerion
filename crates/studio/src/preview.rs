//! Optional capture of the application's own viewport for visual QA.
use eframe::egui;
use std::path::PathBuf;

#[derive(Default)]
pub struct Capture {
    path: Option<PathBuf>,
    frames: u8,
    requested: bool,
    ready_at: Option<std::time::Instant>,
    /// The picture, from the thread that drew it.
    taken: std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<egui::ColorImage>>>>,
}
impl Capture {
    pub fn from_args() -> Self {
        let values: Vec<_> = std::env::args().collect();
        let delay = values
            .windows(2)
            .find(|a| a[0] == "--preview-delay-ms")
            .and_then(|a| a[1].parse::<u64>().ok())
            .unwrap_or(0)
            .min(10000);
        let mut args = std::env::args_os();
        let path = args
            .find(|a| a == "--preview-capture")
            .and_then(|_| args.next())
            .map(PathBuf::from);
        Self {
            path,
            ready_at: Some(std::time::Instant::now() + std::time::Duration::from_millis(delay)),
            ..Default::default()
        }
    }
    pub fn update(&mut self, ctx: &egui::Context) {
        let Some(path) = self.path.as_ref() else {
            return;
        };
        if self
            .ready_at
            .is_some_and(|time| std::time::Instant::now() < time)
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            return;
        }
        let screenshot = self.taken.lock().ok().and_then(|mut taken| taken.take());
        if let Some(screenshot) = screenshot {
            let bytes: Vec<u8> = screenshot
                .pixels()
                .iter()
                .flat_map(|color| color.to_array())
                .collect();
            if let Err(e) = image::save_buffer(
                path,
                &bytes,
                screenshot.width() as u32,
                screenshot.height() as u32,
                image::ColorType::Rgba8,
            ) {
                eprintln!("Could not save preview: {e}");
            }
            self.path = None;
        } else if !self.requested {
            self.frames += 1;
            if self.frames >= 3 {
                let taken = self.taken.clone();
                ctx.request_screenshot(move |image| {
                    if let Ok(mut place) = taken.lock() {
                        *place = Some(image);
                    }
                });
                self.requested = true;
            }
            ctx.request_repaint();
        }
    }
}

/// Bounded viewport override for explicit screenshot runs only.
pub fn viewport_size() -> [f32; 2] {
    let args: Vec<_> = std::env::args().collect();
    if !args.iter().any(|arg| arg == "--preview-capture") {
        return [1440., 950.];
    }
    args.windows(2)
        .find(|pair| pair[0] == "--preview-size")
        .and_then(|pair| pair[1].split_once('x'))
        .and_then(|(width, height)| Some((width.parse::<u32>().ok()?, height.parse::<u32>().ok()?)))
        .filter(|(width, height)| (960..=3840).contains(width) && (640..=2160).contains(height))
        .map_or([1440., 950.], |(width, height)| {
            [width as f32, height as f32]
        })
}
