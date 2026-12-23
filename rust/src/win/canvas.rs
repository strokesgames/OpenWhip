//! Draws the whip into a bitmap just big enough to hold it and hands that to a layered
//! window. Nothing full-screen is ever repainted, which is why this is cheap.

use super::wide;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

const PIXEL_FORMAT_32BPP_PARGB: i32 = 0x000E_200B;

const HALO: u32 = 0xFFFF_FFFF;
const ROPE: u32 = 0xFF11_1111;

#[derive(Clone, Copy)]
pub struct Spark {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub life: f32,
}

pub struct Label {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub color: u32,
    pub alpha: f32,
}

/// Everything in physical screen pixels.
pub struct Scene<'a> {
    pub rope: &'a [(f32, f32)],
    pub sparks: &'a [Spark],
    pub labels: &'a [Label],
    pub scale: f32,
    /// Where clicks should land on us rather than on the app underneath.
    pub grip: Option<(f32, f32)>,
}

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

/// Call once before creating a canvas.
pub fn startup() {
    let input = GdiplusStartupInput {
        GdiplusVersion: 1,
        DebugEventCallback: 0,
        SuppressBackgroundThread: 0,
        SuppressExternalCodecs: 0,
    };
    let mut token = 0;
    // SAFETY: GDI+ stays loaded for the life of the process, so the token is never used.
    unsafe {
        GdiplusStartup(&mut token, &input, null_mut());
    }
}

pub struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u32,
    image: *mut GpBitmap,
    graphics: *mut GpGraphics,
    family: *mut GpFontFamily,
    format: *mut GpStringFormat,
    width: i32,
    height: i32,
}

fn with_alpha(color: u32, alpha: f32) -> u32 {
    let a = (alpha.clamp(0.0, 1.0) * 255.0) as u32;
    (color & 0x00FF_FFFF) | (a << 24)
}

impl Canvas {
    pub fn new(width: i32, height: i32) -> Option<Canvas> {
        let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height; // top-down
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        // SAFETY: every handle is checked before use and released in Drop.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                DeleteDC(dc);
                return None;
            }
            let previous = SelectObject(dc, bitmap);
            let mut canvas = Canvas {
                dc,
                bitmap,
                previous,
                bits: bits.cast(),
                image: null_mut(),
                graphics: null_mut(),
                family: null_mut(),
                format: null_mut(),
                width,
                height,
            };
            GdipCreateBitmapFromScan0(
                width,
                height,
                width * 4,
                PIXEL_FORMAT_32BPP_PARGB,
                bits.cast(),
                &mut canvas.image,
            );
            GdipGetImageGraphicsContext(canvas.image.cast(), &mut canvas.graphics);
            if canvas.graphics.is_null() {
                return None;
            }
            GdipSetSmoothingMode(canvas.graphics, SmoothingModeAntiAlias);
            GdipCreateFontFamilyFromName(wide("Segoe UI").as_ptr(), null_mut(), &mut canvas.family);
            GdipCreateStringFormat(0, 0, &mut canvas.format);
            GdipSetStringFormatAlign(canvas.format, StringAlignmentCenter);
            Some(canvas)
        }
    }

    pub fn fits(&self, frame: &Frame) -> bool {
        frame.width <= self.width && frame.height <= self.height
    }

    /// The smallest rectangle containing everything in the scene.
    pub fn bounds(scene: &Scene) -> Frame {
        let (mut l, mut t, mut r, mut b) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let mut include = |x: f32, y: f32, pad_x: f32, pad_y: f32| {
            l = l.min(x - pad_x);
            t = t.min(y - pad_y);
            r = r.max(x + pad_x);
            b = b.max(y + pad_y);
        };
        let pad = 40.0 * scene.scale;
        for &(x, y) in scene.rope {
            include(x, y, pad, pad);
        }
        for s in scene.sparks {
            include(s.x, s.y, pad, pad);
        }
        for label in scene.labels {
            let half = label.text.chars().count() as f32 * label.size * 0.4 + label.size;
            include(label.x, label.y, half, label.size * 1.5);
        }
        if l > r {
            return Frame { left: 0, top: 0, width: 1, height: 1 };
        }
        let (left, top) = (l.floor() as i32, t.floor() as i32);
        Frame {
            left,
            top,
            width: (r.ceil() as i32 - left).max(1),
            height: (b.ceil() as i32 - top).max(1),
        }
    }

    pub fn draw(&mut self, scene: &Scene, frame: &Frame, background: u32) {
        let width = frame.width.min(self.width) as usize;
        let height = frame.height.min(self.height) as usize;
        // SAFETY: rows stay inside the DIB; GDI+ is flushed before we touch the bits.
        unsafe {
            GdipFlush(self.graphics, FlushIntentionSync);
            for row in 0..height {
                let start = self.bits.add(row * self.width as usize);
                std::slice::from_raw_parts_mut(start, width).fill(background);
            }
            let origin = (frame.left as f32, frame.top as f32);
            if let Some(grip) = scene.grip {
                // Alpha 1 of 255: invisible, but enough to receive the click and hide the cursor.
                self.dot(grip.0 - origin.0, grip.1 - origin.1, 30.0 * scene.scale, 0x0100_0000);
            }
            if scene.rope.len() > 1 {
                self.rope(scene.rope, origin, scene.scale);
            }
            self.sparks(scene.sparks, origin, scene.scale);
            for label in scene.labels {
                self.label(label, origin);
            }
            GdipFlush(self.graphics, FlushIntentionSync);
        }
    }

    pub fn present(&self, window: HWND, frame: &Frame) {
        let position = POINT { x: frame.left, y: frame.top };
        let size = SIZE { cx: frame.width.min(self.width), cy: frame.height.min(self.height) };
        let source = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: all pointers refer to locals that outlive the call.
        unsafe {
            UpdateLayeredWindow(
                window, null_mut(), &position, &size, self.dc, &source, 0, &blend, ULW_ALPHA,
            );
        }
    }

    /// For the render check: write the current frame out as a PNG.
    pub fn save_png(&self, path: &str, frame: &Frame) -> bool {
        const PNG: windows_sys::core::GUID =
            windows_sys::core::GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
        // SAFETY: crops our own bitmap and releases the copy.
        unsafe {
            let mut crop = null_mut();
            GdipCloneBitmapAreaI(
                0,
                0,
                frame.width.min(self.width),
                frame.height.min(self.height),
                PIXEL_FORMAT_32BPP_PARGB,
                self.image,
                &mut crop,
            );
            if crop.is_null() {
                return false;
            }
            let status = GdipSaveImageToFile(crop.cast(), wide(path).as_ptr(), &PNG, null());
            GdipDisposeImage(crop.cast());
            status == Ok
        }
    }

    unsafe fn dot(&self, x: f32, y: f32, radius: f32, color: u32) {
        unsafe {
            let mut brush = null_mut();
            GdipCreateSolidFill(color, &mut brush);
            let d = radius * 2.0;
            GdipFillEllipse(self.graphics, brush.cast(), x - radius, y - radius, d, d);
            GdipDeleteBrush(brush.cast());
        }
    }

    unsafe fn pen(color: u32, width: f32) -> *mut GpPen {
        unsafe {
            let mut pen = null_mut();
            GdipCreatePen1(color, width, UnitPixel, &mut pen);
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapRound);
            GdipSetPenLineJoin(pen, LineJoinRound);
            pen
        }
    }

    /// A smooth curve through the links: Catmull-Rom expressed as Béziers.
    unsafe fn rope(&self, rope: &[(f32, f32)], origin: (f32, f32), scale: f32) {
        let n = rope.len() as isize;
        let at = |i: isize| -> (f32, f32) {
            let p = |j: isize| rope[j as usize];
            let (x, y) = if i < 0 {
                (2.0 * p(0).0 - p(1).0, 2.0 * p(0).1 - p(1).1)
            } else if i >= n {
                (2.0 * p(n - 1).0 - p(n - 2).0, 2.0 * p(n - 1).1 - p(n - 2).1)
            } else {
                p(i)
            };
            (x - origin.0, y - origin.1)
        };
        let point = |(x, y): (f32, f32)| PointF { X: x, Y: y };
        let mut curve = vec![point(at(0))];
        for i in 0..n - 1 {
            let (p0, p1, p2, p3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
            curve.push(point((p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0)));
            curve.push(point((p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0)));
            curve.push(point(p2));
        }

        const THICK_LINKS: usize = 2;
        unsafe {
            // White outline first, so the rope shows on dark and light backgrounds.
            let halo = Self::pen(HALO, 11.0 * scale);
            GdipDrawBeziers(self.graphics, halo, curve.as_ptr(), curve.len() as i32);
            GdipSetPenWidth(halo, 18.0 * scale);
            let grip_points = (THICK_LINKS * 3 + 1).min(curve.len());
            GdipDrawBeziers(self.graphics, halo, curve.as_ptr(), grip_points as i32);
            GdipDeletePen(halo);

            let pen = Self::pen(ROPE, 1.0);
            for i in 0..rope.len() - 1 {
                let t = i as f32 / (rope.len() - 2).max(1) as f32;
                let extra = if i < THICK_LINKS { 5.0 } else { 0.0 };
                GdipSetPenWidth(pen, (7.0 - 2.0 * t + extra) * scale);
                GdipDrawBeziers(self.graphics, pen, curve[i * 3..].as_ptr(), 4);
            }
            GdipDeletePen(pen);
        }
    }

    unsafe fn sparks(&self, sparks: &[Spark], origin: (f32, f32), scale: f32) {
        unsafe {
            let pen = Self::pen(0xFFFF_BE28, 3.0 * scale);
            for s in sparks {
                GdipSetPenColor(pen, with_alpha(0xFFBE28, s.life));
                let (x, y) = (s.x - origin.0, s.y - origin.1);
                GdipDrawLine(self.graphics, pen, x, y, x - s.vx * 2.0, y - s.vy * 2.0);
            }
            GdipDeletePen(pen);
        }
    }

    unsafe fn label(&self, label: &Label, origin: (f32, f32)) {
        let text = wide(&label.text);
        let layout = RectF {
            X: label.x - origin.0 - 600.0,
            Y: label.y - origin.1 - label.size * 0.7,
            Width: 1200.0,
            Height: label.size * 2.0,
        };
        unsafe {
            let mut path = null_mut();
            GdipCreatePath(FillModeWinding, &mut path);
            GdipAddPathString(
                path,
                text.as_ptr(),
                -1,
                self.family,
                FontStyleBold,
                label.size,
                &layout,
                self.format,
            );
            let outline = Self::pen(with_alpha(0x11_1111, label.alpha), label.size / 5.0);
            GdipDrawPath(self.graphics, outline, path);
            let mut brush = null_mut();
            GdipCreateSolidFill(with_alpha(label.color, label.alpha), &mut brush);
            GdipFillPath(self.graphics, brush.cast(), path);
            GdipDeleteBrush(brush.cast());
            GdipDeletePen(outline);
            GdipDeletePath(path);
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: releases exactly what new() created, GDI+ objects before their pixels.
        unsafe {
            GdipDeleteStringFormat(self.format);
            GdipDeleteFontFamily(self.family);
            GdipDeleteGraphics(self.graphics);
            GdipDisposeImage(self.image.cast());
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
