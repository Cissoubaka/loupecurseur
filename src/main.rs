#![cfg_attr(windows, windows_subsystem = "windows")]
//! Loupe Curseur: a small always-on-top window that shows the screen area under the
//! mouse pointer, magnified. Rebuilt from the mechanics sheet (MECHANICS.md).

use eframe::egui::{
    self, Color32, ColorImage, CornerRadius, FontId, Pos2, Rect, Sense, TextureHandle, TextureOptions, Vec2,
};
use std::path::PathBuf;

/// Client area of the original form (3300 x 1950 twips).
const CLIENT_W: f32 = 220.0;
const CLIENT_H: f32 = 130.0;
/// Sunken 3D border of the zoom picture box.
const BORDER: f32 = 2.0;
/// Form1.Tag = "5" at start.
const START_ZOOM: i32 = 5;
/// "-" never goes below this (Command6_Click refuses when zoom < 2).
const MIN_ZOOM: i32 = 1;
/// Frames drawn before the `--screenshot` picture is taken.
const SCREENSHOT_FRAMES: u32 = 120;

const FACE: Color32 = Color32::from_rgb(0xF0, 0xF0, 0xF0);
const HIGHLIGHT: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
const LIGHT: Color32 = Color32::from_rgb(0xE3, 0xE3, 0xE3);
const SHADOW: Color32 = Color32::from_rgb(0xA0, 0xA0, 0xA0);
const DARK: Color32 = Color32::from_rgb(0x69, 0x69, 0x69);

#[cfg(windows)]
mod screen {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        DIB_RGB_COLORS, HDC, SRCCOPY,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DrawIconEx, GetCursorInfo, GetCursorPos, GetIconInfo, CURSORINFO, CURSOR_SHOWING,
        DI_NORMAL, ICONINFO,
    };

    /// Pointer position in physical screen pixels.
    pub fn cursor() -> Option<(i32, i32)> {
        let mut p = POINT { x: 0, y: 0 };
        // SAFETY: plain Win32 call writing into a local POINT.
        if unsafe { GetCursorPos(&mut p) } != 0 {
            Some((p.x, p.y))
        } else {
            None
        }
    }

    /// Copy a rectangle of the whole screen (not of our own window: that was the
    /// original's bug) and return it as RGBA bytes.
    pub fn grab(x: i32, y: i32, w: i32, h: i32) -> Option<Vec<u8>> {
        if w <= 0 || h <= 0 {
            return None;
        }
        // SAFETY: every GDI object created here is released before returning.
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return None;
            }
            let mem = CreateCompatibleDC(screen);
            let bmp = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(mem, bmp);
            let copied = BitBlt(mem, 0, 0, w, h, screen, x, y, SRCCOPY) != 0;
            SelectObject(mem, old);

            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h; // top-down rows
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
            let lines = GetDIBits(
                mem,
                bmp,
                0,
                h as u32,
                buf.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            );

            DeleteObject(bmp);
            DeleteDC(mem);
            ReleaseDC(std::ptr::null_mut(), screen);

            if !copied || lines == 0 {
                return None;
            }
            for px in buf.chunks_exact_mut(4) {
                px.swap(0, 2); // BGRA -> RGBA
                px[3] = 255;
            }
            Some(buf)
        }
    }
}

#[cfg(not(windows))]
mod screen {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{self, ConnectionExt as _};

    /// Pointer position in physical screen pixels.
    pub fn cursor() -> Option<(i32, i32)> {
        let (conn, screen_num) = x11rb::connect(None).ok()?;
        let screen = conn.setup().roots.get(screen_num)?;
        let reply = conn.query_pointer(screen.root).ok()?.reply().ok()?;
        Some((reply.root_x as i32, reply.root_y as i32))
    }

    /// Grab a rectangle of the screen and return it as RGBA bytes.
    pub fn grab(x: i32, y: i32, w: i32, h: i32) -> Option<Vec<u8>> {
        if w <= 0 || h <= 0 {
            return None;
        }

        let (conn, screen_num) = x11rb::connect(None).ok()?;
        let screen = conn.setup().roots.get(screen_num)?;

        // Get the image data from the root window
        let img_reply = conn
            .get_image(
                xproto::ImageFormat::Z_PIXMAP,
                screen.root,
                x as i16,
                y as i16,
                w as u16,
                h as u16,
                u32::MAX,
            )
            .ok()?
            .reply()
            .ok()?;

        let data = img_reply.data.clone();
        if data.is_empty() {
            return None;
        }

        // Convert from the X11 format (usually BGRA or similar) to RGBA
        let mut rgba = Vec::with_capacity((w as usize) * (h as usize) * 4);
        
        // Determine the format based on data length
        let pixel_size = data.len() / ((w as usize) * (h as usize));
        
        if pixel_size == 4 {
            // Most likely BGRA or XRGB format, need to convert
            for chunk in data.chunks_exact(4) {
                if chunk.len() == 4 {
                    // BGRA -> RGBA: swap R and B
                    rgba.push(chunk[2]);
                    rgba.push(chunk[1]);
                    rgba.push(chunk[0]);
                    rgba.push(255); // Alpha
                }
            }
        } else if pixel_size == 3 {
            // BGR format
            for chunk in data.chunks_exact(3) {
                if chunk.len() == 3 {
                    rgba.push(chunk[2]);
                    rgba.push(chunk[1]);
                    rgba.push(chunk[0]);
                    rgba.push(255);
                }
            }
        } else {
            return None;
        }

        if rgba.len() == (w as usize) * (h as usize) * 4 {
            Some(rgba)
        } else {
            None
        }
    }
}

struct LoupeApp {
    zoom: i32,
    texture: Option<TextureHandle>,
    frames: u32,
    screenshot: Option<PathBuf>,
    screenshot_asked: bool,
    target: Option<Target>,
}

/// Where the pointed pixel sits in the last captured image.
#[derive(Clone, Copy)]
struct Target {
    x: i32,
    y: i32,
    src_w: i32,
    src_h: i32,
}

impl LoupeApp {
    fn new(screenshot: Option<PathBuf>) -> Self {
        Self {
            zoom: START_ZOOM,
            texture: None,
            frames: 0,
            screenshot,
            screenshot_asked: false,
            target: None,
        }
    }

    /// Command5 ("+"): step 1, blocked only when the zoom is below 0, so no upper limit.
    fn zoom_in(&mut self) {
        let step = if self.zoom < 0 { 0 } else { 1 };
        self.zoom = self.zoom.saturating_add(step);
    }

    /// Command6 ("-"): step 1, blocked when the zoom is below 2, so it stops at 1.
    fn zoom_out(&mut self) {
        let step = if self.zoom < 2 { 0 } else { 1 };
        self.zoom = (self.zoom - step).max(MIN_ZOOM);
    }

    /// Timer1_Timer (0x402b10): copy the screen around the pointer.
    ///
    /// Original: StretchBlt(Zoom.hDC, 0, 0, Zoom.ScaleWidth, Zoom.ScaleHeight, Form1.hDC,
    ///   PX - (Zoom.ScaleWidth / (2z) + Form1.Left / 15),
    ///   PY - (Zoom.ScaleHeight / (2z) + Form1.Top / 15 + 23),
    ///   Zoom.Width / z, Zoom.Height / z, SRCCOPY)
    /// The fix reads the whole screen, so the "+ form position (+23)" terms that turned
    /// screen coordinates into form coordinates are dropped. Everything else is kept.
    fn refresh(&mut self, ctx: &egui::Context, client: Rect, inner: Rect) {
        let ppp = ctx.pixels_per_point();
        let z = self.zoom.max(MIN_ZOOM) as f32;
        // Zoom.Width / Zoom.Height (outer size, 0x80 / 0x88) and
        // Zoom.ScaleWidth / Zoom.ScaleHeight (inner size, 0x108 / 0x110), in screen pixels.
        let width = client.width() * ppp;
        let height = client.height() * ppp;
        let scale_w = inner.width() * ppp;
        let scale_h = inner.height() * ppp;
        let src_w = fp_i4(width / z).max(1);
        let src_h = fp_i4(height / z).max(1);
        let Some((px, py)) = screen::cursor() else { return };
        let x = fp_i4(px as f32 - scale_w / (2.0 * z));
        let y = fp_i4(py as f32 - scale_h / (2.0 * z));
        if let Some(rgba) = screen::grab(x, y, src_w, src_h) {
            // The pixel under the pointer, in the captured image.
            self.target = Some(Target {
                x: px - x,
                y: py - y,
                src_w,
                src_h,
            });
            let image = ColorImage::from_rgba_unmultiplied([src_w as usize, src_h as usize], &rgba);
            match &mut self.texture {
                Some(t) => t.set(image, TextureOptions::NEAREST),
                None => {
                    self.texture = Some(ctx.load_texture("zoom", image, TextureOptions::NEAREST))
                }
            }
        }
    }

    fn save_screenshot(&self, image: &ColorImage) {
        let Some(path) = &self.screenshot else { return };
        let [w, h] = image.size;
        let mut bytes = Vec::with_capacity(w * h * 4);
        for c in &image.pixels {
            bytes.extend_from_slice(&c.to_srgba_unmultiplied());
        }
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(dir);
            }
        }
        if let Err(e) =
            image::save_buffer(path, &bytes, w as u32, h as u32, image::ExtendedColorType::Rgba8)
        {
            eprintln!("could not save screenshot: {e}");
        }
    }
}

/// VB6 __vbaFpI4: float to Long, rounding halves to the even neighbour.
fn fp_i4(v: f32) -> i32 {
    v.round_ties_even() as i32
}

/// Classic raised (or pressed) 3D frame, like a VB6 command button.
fn draw_button_frame(painter: &egui::Painter, r: Rect, pressed: bool) {
    painter.rect_filled(r, CornerRadius::ZERO, FACE);
    let (tl_out, br_out, tl_in, br_in) = if pressed {
        (DARK, HIGHLIGHT, SHADOW, LIGHT)
    } else {
        (HIGHLIGHT, DARK, LIGHT, SHADOW)
    };
    bevel(painter, r, tl_out, br_out);
    bevel(painter, r.shrink(1.0), tl_in, br_in);
}

/// Sunken 3D frame (picture box border).
fn draw_sunken(painter: &egui::Painter, r: Rect) {
    bevel(painter, r, SHADOW, HIGHLIGHT);
    bevel(painter, r.shrink(1.0), DARK, LIGHT);
}

/// One-pixel bevel: top and left lines in `tl`, bottom and right in `br`.
fn bevel(painter: &egui::Painter, r: Rect, tl: Color32, br: Color32) {
    let px = |x0: f32, y0: f32, x1: f32, y1: f32, c: Color32| {
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1)),
            CornerRadius::ZERO,
            c,
        );
    };
    px(r.min.x, r.min.y, r.max.x, r.min.y + 1.0, tl);
    px(r.min.x, r.min.y, r.min.x + 1.0, r.max.y, tl);
    px(r.min.x, r.max.y - 1.0, r.max.x, r.max.y, br);
    px(r.max.x - 1.0, r.min.y, r.max.x, r.max.y, br);
}

/// A tiny clickable command button; returns true when clicked.
fn command_button(ui: &mut egui::Ui, id: &str, r: Rect, label: &str) -> bool {
    let resp = ui.interact(r, ui.id().with(id), Sense::click());
    let pressed = resp.is_pointer_button_down_on();
    let painter = ui.painter_at(r);
    draw_button_frame(&painter, r, pressed);
    if !label.is_empty() {
        let offset = if pressed { Vec2::splat(1.0) } else { Vec2::ZERO };
        painter.text(
            r.center() + offset,
            egui::Align2::CENTER_CENTER,
            label,
            FontId::proportional(11.0),
            Color32::BLACK,
        );
    }
    resp.clicked()
}

impl eframe::App for LoupeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frames += 1;

        // Always on top, on Linux. eframe maps the window only after its first frame, and winit
        // asks the X11 window manager for "above" before that, which openbox and others ignore
        // for a window not yet shown: clicking StatGraph then hid the magnifier. Ask again once
        // the window is shown, and about once a second after that.
        #[cfg(not(any(windows, target_os = "macos")))]
        if self.screenshot.is_none() && (self.frames == 3 || self.frames % 60 == 0) {
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
        }

        // The picture the person asked for with --screenshot.
        let shot = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = shot {
            self.save_screenshot(&image);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(FACE))
            .show(ctx, |ui| {
                let origin = ui.max_rect().min;
                let client = Rect::from_min_size(origin, Vec2::new(CLIENT_W, CLIENT_H));
                let inner = client.shrink(BORDER);

                // Zoom picture box: magnified screen around the pointer.
                self.refresh(ctx, client, inner);
                let painter = ui.painter_at(client);
                painter.rect_filled(client, CornerRadius::ZERO, FACE);
                if let Some(tex) = &self.texture {
                    painter.image(
                        tex.id(),
                        inner,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                if let (Some(_), Some(t)) = (&self.texture, self.target) {
                    draw_reticle(&ui.painter_at(inner), inner, t);
                }
                draw_sunken(&painter, client);

                // The original's little Command1 button in the middle of the zoom area is
                // left out on purpose (the person asked to remove it).

                // "+" (Command5) and "-" (Command6), "-" drawn on top as in the original.
                let plus = Rect::from_min_size(origin, Vec2::new(10.0, 16.0));
                let minus = Rect::from_min_size(origin + Vec2::new(9.0, -3.0), Vec2::new(13.0, 19.0));
                if command_button(ui, "plus", plus, "+") {
                    self.zoom_in();
                }
                if command_button(ui, "minus", minus.intersect(client), "-") {
                    self.zoom_out();
                }
            });

        if self.screenshot.is_some() && !self.screenshot_asked && self.frames >= SCREENSHOT_FRAMES {
            self.screenshot_asked = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }

        // Timer1 ran every millisecond; redraw continuously, focused or not.
        ctx.request_repaint();
    }
}

/// A small magnifying-glass icon drawn in code.
fn icon() -> egui::IconData {
    let n = 32usize;
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let d = ((fx - 13.0).powi(2) + (fy - 13.0).powi(2)).sqrt();
            let on_handle = fx > 19.0 && fy > 19.0 && (fx - fy).abs() < 3.5 && fx < 30.0;
            let c: Option<[u8; 4]> = if (8.0..=10.5).contains(&(d - 0.0)) && d >= 8.0 {
                Some([40, 40, 40, 255])
            } else if d < 8.0 {
                Some([170, 210, 255, 255])
            } else if on_handle {
                Some([90, 60, 30, 255])
            } else {
                None
            };
            if let Some(c) = c {
                rgba[(y * n + x) * 4..(y * n + x) * 4 + 4].copy_from_slice(&c);
            }
        }
    }
    egui::IconData { rgba, width: n as u32, height: n as u32 }
}

/// Reticle colour; drawn over a dark outline so it stays visible on any background.
const RETICLE: Color32 = Color32::from_rgb(0xFF, 0x00, 0xFF);
const RETICLE_OUTLINE: Color32 = Color32::from_rgb(0x00, 0x00, 0x00);

/// Cross-shaped reticle around the pointed pixel: a frame around the magnified pixel
/// and four arms that stop short of it, so the pixel itself is never covered.
fn draw_reticle(painter: &egui::Painter, inner: Rect, t: Target) {
    // Size of one source pixel once stretched into the zoom area.
    let cell = Vec2::new(inner.width() / t.src_w as f32, inner.height() / t.src_h as f32);
    let min = inner.min + Vec2::new(t.x as f32 * cell.x, t.y as f32 * cell.y);
    let pixel = Rect::from_min_size(min, cell);
    let c = pixel.center();

    // The frame sits just outside the pixel; the arms start a little further out.
    let frame = pixel.expand(1.0);
    let gap_x = frame.width() / 2.0 + 2.0;
    let gap_y = frame.height() / 2.0 + 2.0;
    let arm = 12.0;
    let arms = [
        [Pos2::new(c.x, c.y - gap_y - arm), Pos2::new(c.x, c.y - gap_y)],
        [Pos2::new(c.x, c.y + gap_y), Pos2::new(c.x, c.y + gap_y + arm)],
        [Pos2::new(c.x - gap_x - arm, c.y), Pos2::new(c.x - gap_x, c.y)],
        [Pos2::new(c.x + gap_x, c.y), Pos2::new(c.x + gap_x + arm, c.y)],
    ];

    let outline = egui::Stroke::new(3.0, RETICLE_OUTLINE);
    let colour = egui::Stroke::new(1.0, RETICLE);
    for stroke in [outline, colour] {
        for seg in arms {
            painter.line_segment(seg, stroke);
        }
        painter.rect_stroke(frame, CornerRadius::ZERO, stroke, egui::StrokeKind::Middle);
    }
}

fn main() -> eframe::Result<()> {
    let mut screenshot: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--screenshot" {
            screenshot = args.next().map(PathBuf::from);
        }
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Zoom du Curseur")
        .with_inner_size([CLIENT_W, CLIENT_H])
        .with_resizable(false)
        .with_maximize_button(false)
        .with_minimize_button(false)
        .with_icon(icon());

    if screenshot.is_some() {
        viewport = viewport.with_active(false);
        #[cfg(windows)]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
        #[cfg(not(windows))]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnTop);
        }
    } else {
        // Form_Load: SetWindowPos(HWND_TOPMOST).
        viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnTop);
    }

    let mut options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };
    #[cfg(target_os = "macos")]
    if screenshot.is_some() {
        use eframe::egui_winit::winit::platform::macos::EventLoopBuilderExtMacOS;
        options.event_loop_builder = Some(Box::new(|b| {
            b.with_activate_ignoring_other_apps(false);
        }));
    }
    #[cfg(not(target_os = "macos"))]
    let _ = &mut options;

    eframe::run_native(
        "Zoom du Curseur",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::light());
            Ok(Box::new(LoupeApp::new(screenshot)))
        }),
    )
}
