//! Some Windows OpenGL surfaces display transparent pixels as black. Limit
//! the native bar to the same rounded rectangle as its egui panel.

use eframe::egui::Vec2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shape {
    width: i32,
    height: i32,
    diameter: i32,
}

impl Shape {
    fn from_viewport(points: Vec2, scale: f32, radius: u8) -> Option<Self> {
        let width = (points.x * scale).round() as i32;
        let height = (points.y * scale).round() as i32;
        let diameter = (2.0 * f32::from(radius) * scale).round() as i32;
        let diameter = diameter.min(width).min(height);
        (diameter > 0 && width < i32::MAX && height < i32::MAX).then_some(Self {
            width,
            height,
            diameter,
        })
    }
}

#[cfg(windows)]
#[derive(Default)]
pub(super) struct BarRegion {
    applied: Option<(std::num::NonZeroIsize, Shape)>,
}

#[cfg(windows)]
impl BarRegion {
    pub(super) fn is_applied(&self) -> bool {
        self.applied.is_some()
    }

    pub(super) fn sync(&mut self, frame: &eframe::Frame, ctx: &eframe::egui::Context, radius: u8) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn};

        let Ok(handle) = frame.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(window) = handle.as_raw() else {
            return;
        };
        // Use the current drawable size, not the next size requested by fit_size.
        let Some(shape) =
            Shape::from_viewport(ctx.viewport_rect().size(), ctx.pixels_per_point(), radius)
        else {
            return;
        };
        let key = (window.hwnd, shape);
        if self.applied == Some(key) {
            return;
        }

        // SAFETY: the frame owns this undecorated HWND on the UI thread.
        // GDI excludes the bottom and right edges of the rounded rectangle.
        // Windows takes ownership of the region only if SetWindowRgn succeeds.
        unsafe {
            let region = CreateRoundRectRgn(
                0,
                0,
                shape.width + 1,
                shape.height + 1,
                shape.diameter,
                shape.diameter,
            );
            if region.is_null() {
                return;
            }
            if SetWindowRgn(window.hwnd.get() as _, region, 1) == 0 {
                DeleteObject(region);
            } else {
                self.applied = Some(key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bar::{PANEL_RADIUS, PILL_RADIUS};

    #[test]
    fn pill_and_panel_use_different_regions_even_before_resize() {
        // The first frame after toggling can still have the old window size.
        let size = Vec2::new(360.0, 50.0);
        let pill = Shape::from_viewport(size, 1.5, PILL_RADIUS).unwrap();
        let panel = Shape::from_viewport(size, 1.5, PANEL_RADIUS).unwrap();
        assert_eq!((pill.width, pill.height, pill.diameter), (540, 75, 72));
        assert_eq!(panel.diameter, 66);
        assert_ne!(pill, panel);
    }

    #[test]
    fn physical_bounds_round_to_pixels_and_clamp_the_diameter() {
        let size = Vec2::new(752.0, 263.0 / 1.5);
        let shape = Shape::from_viewport(size, 1.5, PANEL_RADIUS).unwrap();
        assert_eq!((shape.width, shape.height), (1128, 263));
        for (scale, diameter) in [(1.0, 44), (1.25, 55), (2.0, 88)] {
            assert_eq!(
                Shape::from_viewport(size, scale, PANEL_RADIUS)
                    .unwrap()
                    .diameter,
                diameter
            );
        }
        let short = Shape::from_viewport(Vec2::new(360.0, 40.0), 1.5, PILL_RADIUS).unwrap();
        assert_eq!(short.diameter, 60);
        assert_eq!(Shape::from_viewport(Vec2::ZERO, 1.5, PILL_RADIUS), None);
    }
}
