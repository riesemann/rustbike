//! The project's mark, for the head of the home screen.
//!
//! It is the **dark-background** file of the two in `assets/`: its wordmark and its radio wave are drawn in
//! white, which is right on this app's navy and would be half invisible on a light page. The raster next to
//! that SVG exists because egui has no SVG renderer, and one picture that never changes is not worth a new
//! dependency — the pixels go through the same `image` crate the tile store already uses.
//!
//! Gemini designed it, Nico Todesko reworked it; the credits are in the README.

use egui::{ColorImage, TextureHandle, TextureOptions};

/// The artwork, compiled into the binary the way the built-in routes are: it belongs to the app, not to the
/// place the app happens to run in.
const ART: &[u8] = include_bytes!("../../assets/logo-on-dark.png");

/// The name the texture is registered under, so a test can ask what the screen drew.
pub const TEXTURE: &str = "rustbike-logo";

/// How tall the mark is drawn, in points, before `text_scale`.
///
/// It stands where the screen used to print its own name. The wordmark is *in* the picture, so a label under
/// it would say "rustbike" twice — the printed title survives only as the fallback for a picture that will not
/// decode, because a headless screen is worse than a plain one.
pub const LOGO_PT: f32 = 96.0;

/// Decode the artwork. Kept apart from [`texture`] so that the asset itself can be checked without a context.
pub fn pixels() -> Result<ColorImage, String> {
    let img = image::load_from_memory(ART)
        .map_err(|e| format!("decode the logo: {e}"))?
        .to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

/// Upload the artwork once. The caller keeps the handle: a texture lives in the context that made it, so the
/// screen that draws it is the right owner — and no other screen has to know this exists.
pub fn texture(ctx: &egui::Context) -> Result<TextureHandle, String> {
    Ok(ctx.load_texture(TEXTURE, pixels()?, TextureOptions::LINEAR))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shape it is drawn in comes from the picture itself, so what is worth pinning is that the asset
    /// really is the artwork: rasterised large enough to be scaled up, in the delivered proportions, and
    /// carrying the brand's amber. `include_bytes!` catches a *missing* file at compile time — not one that
    /// is the wrong picture.
    #[test]
    fn the_asset_is_the_artwork_in_the_projects_amber() {
        let img = pixels().expect("the logo decodes");
        let [w, h] = img.size;
        assert!(
            w >= 256,
            "rasterised big enough to be scaled up: {w} px wide"
        );
        let aspect = w as f32 / h as f32;
        assert!(
            (aspect - 227.127 / 185.703).abs() < 0.01,
            "the delivered proportions: {w}x{h} = {aspect}"
        );
        assert!(
            img.pixels.iter().any(|p| p.a() > 0),
            "the artwork stands on transparency, not on a painted background"
        );
        let amber = img
            .pixels
            .iter()
            .filter(|p| p.a() > 200 && p.r() == 0xFB && p.g() == 0xBA && p.b() == 0x00)
            .count();
        assert!(
            amber > 500,
            "the amber #fbba00 is what most of it is drawn in: {amber} px"
        );
    }
}
