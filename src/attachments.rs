use anyhow::{Context, Result, bail};
use arboard::Clipboard;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{DynamicImage, ImageFormat, ImageReader};
use serde_json::{Value, json};
use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};

const MAX_FILE_BYTES: u64 = 24 * 1024 * 1024;
const MAX_PIXELS: u64 = 32_000_000;

#[derive(Clone, Debug)]
pub struct Attachment {
    pub label: String,
    pub block: Value,
}

#[derive(Clone, Debug)]
pub enum Paste {
    Image(Attachment),
    Text(String),
}

fn image_attachment(label: String, bytes: &[u8]) -> Result<Attachment> {
    if bytes.len() as u64 > MAX_FILE_BYTES {
        bail!("Image exceeds the 24 MiB attachment limit");
    }
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .context("Unsupported image format (use PNG, JPEG, GIF, or WebP)")?;
    let (width, height) = reader
        .into_dimensions()
        .context("Could not read image dimensions")?;
    if width == 0 || height == 0 || width as u64 * height as u64 > MAX_PIXELS {
        bail!("Image dimensions exceed the 32 megapixel attachment limit");
    }
    let decoded = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()?
        .decode()
        .context("Could not decode image")?;
    make_png(label, decoded)
}

fn make_png(label: String, image: DynamicImage) -> Result<Attachment> {
    let mut png = Cursor::new(Vec::new());
    image
        .write_to(&mut png, ImageFormat::Png)
        .context("Could not encode image as PNG")?;
    if png.get_ref().len() as u64 > MAX_FILE_BYTES {
        bail!("Decoded image exceeds the 24 MiB attachment limit");
    }
    Ok(Attachment {
        label,
        block: json!({
            "type": "image",
            "source": {"type":"base64", "media_type":"image/png", "data":STANDARD.encode(png.get_ref())}
        }),
    })
}

pub fn from_path(path: &Path) -> Result<Attachment> {
    let metadata =
        fs::metadata(path).with_context(|| format!("Cannot read attachment {}", path.display()))?;
    if !metadata.is_file() {
        bail!("Attachment must be a file");
    }
    if metadata.len() > MAX_FILE_BYTES {
        bail!("Image exceeds the 24 MiB attachment limit");
    }
    let bytes =
        fs::read(path).with_context(|| format!("Cannot read attachment {}", path.display()))?;
    let label = path
        .file_name()
        .and_then(|x| x.to_str())
        .unwrap_or("image")
        .to_owned();
    image_attachment(label, &bytes)
}

fn clipboard_paths(text: &str) -> Vec<PathBuf> {
    text.lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            let s = s
                .strip_prefix("file:///")
                .map(|x| x.replace('/', "\\"))
                .unwrap_or_else(|| s.to_owned());
            // Explorer and many clipboard managers wrap copied paths in quotes.
            PathBuf::from(s.trim_matches(|c| c == '"' || c == '\''))
        })
        .filter(|p| p.is_file())
        .collect()
}

pub fn clipboard() -> Result<Paste> {
    let mut clipboard = Clipboard::new().context("Could not access clipboard")?;
    if let Ok(image) = clipboard.get_image() {
        if image.width == 0
            || image.height == 0
            || image.width as u64 * image.height as u64 > MAX_PIXELS
        {
            bail!("Clipboard image dimensions exceed the 32 megapixel attachment limit");
        }
        let rgba = image::RgbaImage::from_raw(
            image.width as u32,
            image.height as u32,
            image.bytes.into_owned(),
        )
        .context("Clipboard returned invalid image data")?;
        return Ok(Paste::Image(make_png(
            "clipboard.png".into(),
            DynamicImage::ImageRgba8(rgba),
        )?));
    }
    let text = clipboard
        .get_text()
        .context("Clipboard contains neither an image nor text")?;
    if text.len() < 4096
        && !text.contains(['\n', '\r'])
        && let Some(path) = clipboard_paths(&text).first()
        && path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp"
            )
        })
    {
        return Ok(Paste::Image(from_path(path)?));
    }
    Ok(Paste::Text(text))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tiny_png() -> Vec<u8> {
        let image = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            2,
            2,
            image::Rgba([1, 2, 3, 255]),
        ));
        let mut out = Cursor::new(Vec::new());
        image.write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn image_block_is_messages_compatible_png() {
        let a = image_attachment("test.webp".into(), &tiny_png()).unwrap();
        assert_eq!(a.label, "test.webp");
        assert_eq!(a.block["type"], "image");
        assert_eq!(a.block["source"]["media_type"], "image/png");
        let data = STANDARD
            .decode(a.block["source"]["data"].as_str().unwrap())
            .unwrap();
        assert_eq!(
            ImageReader::new(Cursor::new(data))
                .with_guessed_format()
                .unwrap()
                .into_dimensions()
                .unwrap(),
            (2, 2)
        );
    }

    #[test]
    fn rejects_invalid_and_oversized_images() {
        assert!(image_attachment("bad".into(), b"not an image").is_err());
        assert!(image_attachment("large".into(), &vec![0; MAX_FILE_BYTES as usize + 1]).is_err());
    }

    #[test]
    fn path_loader_reads_supported_image() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tiny.png");
        fs::write(&path, tiny_png()).unwrap();
        let a = from_path(&path).unwrap();
        assert_eq!(a.label, "tiny.png");
        assert_eq!(a.block["source"]["media_type"], "image/png");
    }
}
