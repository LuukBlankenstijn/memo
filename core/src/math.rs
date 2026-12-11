use ratex_layout::{LayoutOptions, layout, to_display_list};
use ratex_render::{RenderOptions, render_to_png};
use ratex_types::color::Color;

const PADDING: f32 = 2.0;

#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[derive(Clone, Debug, PartialEq)]
pub struct Formula {
    pub png: Vec<u8>,
    pub width: f32,
    pub height: f32,
    pub baseline: f32,
}

pub fn render(latex: &str, font_size: f32, scale: f32, color: &str) -> Option<Formula> {
    let nodes = ratex_parser::parse(latex).ok()?;
    let options = LayoutOptions {
        color: Color::from_hex(color)?,
        ..LayoutOptions::default()
    };
    let root = layout(&nodes, &options);
    let png = render_to_png(
        &to_display_list(&root),
        &RenderOptions {
            font_size,
            padding: PADDING,
            background_color: Color::new(0.0, 0.0, 0.0, 0.0),
            device_pixel_ratio: scale,
            ..RenderOptions::default()
        },
    )
    .ok()?;
    let em = |size: f64| size as f32 * font_size;
    Some(Formula {
        png,
        width: em(root.width) + 2.0 * PADDING,
        height: em(root.height + root.depth) + 2.0 * PADDING,
        baseline: em(root.height) + PADDING,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typesets_with_baseline_inside_the_image() {
        let formula = render(r"\frac{a}{b} + x^2", 16.0, 2.0, "#336699").unwrap();
        assert!(formula.baseline > 0.0 && formula.baseline < formula.height);
        let decoder = png::Decoder::new(std::io::Cursor::new(&formula.png));
        let mut reader = decoder.read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut pixels).unwrap();
        assert_eq!(info.color_type, png::ColorType::Rgba);
        let rgba: Vec<&[u8]> = pixels[..info.buffer_size()].chunks(4).collect();
        assert_eq!(rgba[0][3], 0);
        let ink = rgba.iter().max_by_key(|pixel| pixel[3]).unwrap();
        assert_eq!(&ink[..3], &[0x33, 0x66, 0x99]);
        assert!(formula.width > 0.0 && formula.height > 0.0);
    }

    #[test]
    fn rejects_invalid_latex_and_colors() {
        assert_eq!(render(r"\frac{a", 16.0, 1.0, "#000000"), None);
        assert_eq!(render("x", 16.0, 1.0, "black"), None);
    }
}
