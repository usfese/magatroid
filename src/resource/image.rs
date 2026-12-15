//! CPU 内存中的图片资源。

use super::{LoadContext, Resource, ResourceError};

/// 从 PNG 或 JPEG 解码得到的 CPU 图片。
///
/// 像素按从上到下、从左到右顺序存储，每像素依次为 R、G、B、A，
/// 每个通道 8 位。高位深图片会转换为 8 位；不保留颜色配置和方向元数据，
/// 也不指定 GPU 采样时使用的颜色空间。
#[derive(Debug)]
pub struct Image {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Image {
    /// 图片宽度，单位为像素。
    pub fn width(&self) -> u32 {
        self.width
    }

    /// 图片高度，单位为像素。
    pub fn height(&self) -> u32 {
        self.height
    }

    /// 返回紧密排列的 RGBA8 像素字节。
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
}

impl Resource for Image {
    fn load(context: &mut LoadContext<'_>, bytes: Vec<u8>) -> Result<Self, ResourceError> {
        let decoded = ::image::load_from_memory(&bytes).map_err(|error| ResourceError::Decode {
            path: context.path().clone(),
            message: error.to_string(),
        })?;
        let rgba = decoded.into_rgba8();
        Ok(Self {
            width: rgba.width(),
            height: rgba.height(),
            pixels: rgba.into_raw(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resource::{ResourceManager, ResourceSource};
    use std::{cell::Cell, io, path::Path, rc::Rc};

    struct MemorySource {
        bytes: Vec<u8>,
        reads: Rc<Cell<usize>>,
    }

    impl ResourceSource for MemorySource {
        fn read(&mut self, _path: &Path) -> io::Result<Vec<u8>> {
            self.reads.set(self.reads.get() + 1);
            Ok(self.bytes.clone())
        }
    }

    fn manager(bytes: Vec<u8>, reads: &Rc<Cell<usize>>) -> ResourceManager {
        let mut manager = ResourceManager::new();
        manager
            .mount(
                "game",
                MemorySource {
                    bytes,
                    reads: Rc::clone(reads),
                },
            )
            .unwrap();
        manager
    }

    #[test]
    fn png_load_preserves_rgba_pixels_and_uses_cache() {
        use ::image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
        let expected = [255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, 4, 5, 6, 255];
        let mut encoded = Vec::new();
        PngEncoder::new(&mut encoded)
            .write_image(&expected, 2, 2, ExtendedColorType::Rgba8)
            .unwrap();
        let reads = Rc::new(Cell::new(0));
        let mut manager = manager(encoded, &reads);
        let image = manager.load::<Image>("game:/picture.png").unwrap();
        assert_eq!((image.width(), image.height()), (2, 2));
        assert_eq!(image.pixels(), expected);
        let same = manager.load::<Image>("game:/picture.png").unwrap();
        assert!(image.ptr_eq(&same));
        assert_eq!(reads.get(), 1);
    }

    #[test]
    fn jpeg_load_converts_rgb_to_rgba() {
        use ::image::{ExtendedColorType, codecs::jpeg::JpegEncoder};
        let mut encoded = Vec::new();
        JpegEncoder::new_with_quality(&mut encoded, 100)
            .encode(
                &[128, 128, 128, 128, 128, 128],
                2,
                1,
                ExtendedColorType::Rgb8,
            )
            .unwrap();
        let mut manager = manager(encoded, &Rc::new(Cell::new(0)));
        let image = manager.load::<Image>("game:/picture.jpg").unwrap();
        assert_eq!((image.width(), image.height()), (2, 1));
        for pixel in image.pixels().chunks_exact(4) {
            assert!(pixel[..3].iter().all(|value| value.abs_diff(128) <= 2));
            assert_eq!(pixel[3], 255);
        }
    }

    #[test]
    fn invalid_image_returns_decode_error_with_resource_path() {
        let mut manager = manager(b"not an image".to_vec(), &Rc::new(Cell::new(0)));
        let result = manager.load::<Image>("game:/broken.png");
        assert!(
            matches!(result, Err(ResourceError::Decode { path, .. }) if path.to_string() == "game:/broken.png")
        );
    }
}
