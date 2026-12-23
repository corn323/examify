use super::resize::{resize_gray, GrayImage, ResizeFilter};
use crate::error::{AppError, AppResult};
use crate::model::OcrModelConfig;

#[derive(Debug, Clone)]
pub struct RgbaImage {
    pub data: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

pub const MEAN: f64 = 0.7931;
pub const STD: f64 = 0.1738;
pub const PADDING_MULTIPLE: usize = 32;

fn round_to_uint8(value: f64) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

pub fn crop_to_content(input: &RgbaImage) -> AppResult<GrayImage> {
    let pixel_count = input.width * input.height;
    let mut luminance = vec![0u8; pixel_count];
    let mut alpha = vec![0u8; pixel_count];

    let mut alpha_sum = 0.0f64;
    let mut alpha_sum_sq = 0.0f64;
    for i in 0..pixel_count {
        let offset = i * 4;
        let r = f64::from(input.data[offset]);
        let g = f64::from(input.data[offset + 1]);
        let b = f64::from(input.data[offset + 2]);
        let a = input.data[offset + 3];
        luminance[i] = (0.299 * r + 0.587 * g + 0.114 * b).round() as u8;
        alpha[i] = a;
        alpha_sum += f64::from(a);
        alpha_sum_sq += f64::from(a) * f64::from(a);
    }

    let alpha_mean = alpha_sum / pixel_count as f64;
    let alpha_variance = alpha_sum_sq / pixel_count as f64 - alpha_mean * alpha_mean;
    let use_alpha = alpha_variance > 1e-6;

    let mut data = vec![0.0f64; pixel_count];
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    for i in 0..pixel_count {
        let value = if use_alpha {
            255.0 - f64::from(alpha[i])
        } else {
            f64::from(luminance[i])
        };
        data[i] = value;
        if value < min {
            min = value;
        }
        if value > max {
            max = value;
        }
    }
    if max <= min {
        return Err(AppError::handler(
            "圖片中找不到可辨識的內容，請確認選取的區域包含公式。",
        ));
    }

    let range = max - min;
    let mut sum = 0.0f64;
    for value in data.iter_mut() {
        *value = ((*value - min) / range) * 255.0;
        sum += *value;
    }
    let mean = sum / pixel_count as f64;

    let mut mask = vec![0u8; pixel_count];
    if mean > 128.0 {
        for i in 0..pixel_count {
            mask[i] = if data[i] < 128.0 { 255 } else { 0 };
        }
    } else {
        for i in 0..pixel_count {
            mask[i] = if data[i] > 128.0 { 255 } else { 0 };
            data[i] = 255.0 - data[i];
        }
    }

    let mut x_min = input.width;
    let mut y_min = input.height;
    let mut x_max: i64 = -1;
    let mut y_max: i64 = -1;
    for y in 0..input.height {
        for x in 0..input.width {
            if mask[y * input.width + x] != 0 {
                if x < x_min {
                    x_min = x;
                }
                if x as i64 > x_max {
                    x_max = x as i64;
                }
                if y < y_min {
                    y_min = y;
                }
                if y as i64 > y_max {
                    y_max = y as i64;
                }
            }
        }
    }
    if x_max < x_min as i64 || y_max < y_min as i64 {
        return Err(AppError::handler(
            "圖片中找不到可辨識的內容，請確認選取的區域包含公式。",
        ));
    }

    let crop_width = (x_max - x_min as i64 + 1) as usize;
    let crop_height = (y_max - y_min as i64 + 1) as usize;
    let padded_width = crop_width.div_ceil(PADDING_MULTIPLE) * PADDING_MULTIPLE;
    let padded_height = crop_height.div_ceil(PADDING_MULTIPLE) * PADDING_MULTIPLE;
    let mut output = vec![255u8; padded_width * padded_height];

    for y in 0..crop_height {
        for x in 0..crop_width {
            let source = data[(y + y_min) * input.width + (x + x_min)];
            output[y * padded_width + x] = round_to_uint8(source);
        }
    }

    Ok(GrayImage {
        data: output,
        width: padded_width,
        height: padded_height,
    })
}

pub fn minmax_size(img: &GrayImage, config: &OcrModelConfig) -> GrayImage {
    let mut current = img.clone();
    let max_dims = [config.max_width, config.max_height];
    let ratios = [
        current.width as f64 / max_dims[0] as f64,
        current.height as f64 / max_dims[1] as f64,
    ];
    let max_ratio = ratios[0].max(ratios[1]);
    if max_ratio > 1.0 {
        let width = ((current.width as f64 / max_ratio).floor() as usize).max(1);
        let height = ((current.height as f64 / max_ratio).floor() as usize).max(1);
        current = resize_gray(
            &current,
            width as f64,
            height as f64,
            ResizeFilter::Bilinear,
        );
    }

    let target_width = current.width.max(config.min_width);
    let target_height = current.height.max(config.min_height);
    if target_width != current.width || target_height != current.height {
        let mut padded = vec![255u8; target_width * target_height];
        for y in 0..current.height {
            padded[y * target_width..y * target_width + current.width]
                .copy_from_slice(&current.data[y * current.width..(y + 1) * current.width]);
        }
        current = GrayImage {
            data: padded,
            width: target_width,
            height: target_height,
        };
    }
    current
}

pub fn to_tensor(img: &GrayImage) -> Vec<f32> {
    let mean = MEAN * 255.0;
    let inverse_std = 1.0 / (STD * 255.0);
    img.data
        .iter()
        .map(|value| ((f64::from(*value) - mean) * inverse_std) as f32)
        .collect()
}

pub fn pad_to_multiple(img: &GrayImage) -> GrayImage {
    let width = img.width.div_ceil(PADDING_MULTIPLE) * PADDING_MULTIPLE;
    let height = img.height.div_ceil(PADDING_MULTIPLE) * PADDING_MULTIPLE;
    if width == img.width && height == img.height {
        return img.clone();
    }
    let mut padded = vec![255u8; width * height];
    for y in 0..img.height {
        padded[y * width..y * width + img.width]
            .copy_from_slice(&img.data[y * img.width..(y + 1) * img.width]);
    }
    GrayImage {
        data: padded,
        width,
        height,
    }
}

pub fn resize_for_loop(
    img: &GrayImage,
    ratio: f64,
    width: usize,
    height: usize,
    config: &OcrModelConfig,
) -> GrayImage {
    let filter = if ratio > 1.0 {
        ResizeFilter::Bilinear
    } else {
        ResizeFilter::Lanczos
    };
    let resized = resize_gray(img, width as f64, height as f64, filter);
    let limited = minmax_size(&resized, config);
    pad_to_multiple(&limited)
}

pub fn argmax(values: &[f32]) -> usize {
    let mut best = 0usize;
    let mut best_value = f32::NEG_INFINITY;
    for (index, value) in values.iter().enumerate() {
        if *value > best_value {
            best_value = *value;
            best = index;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tensor_normalization_matches_expected_range() {
        let image = GrayImage {
            data: vec![0, 255],
            width: 2,
            height: 1,
        };
        let tensor = to_tensor(&image);
        assert!(tensor[0] < -4.0);
        assert!(tensor[1] > 1.0);
    }

    #[test]
    fn argmax_finds_largest() {
        assert_eq!(argmax(&[0.1, 5.0, 2.0]), 1);
        assert_eq!(argmax(&[]), 0);
    }

    fn make_rgba(width: usize, height: usize, draw: impl Fn(usize, usize) -> [u8; 4]) -> RgbaImage {
        let mut data = vec![0u8; width * height * 4];
        for y in 0..height {
            for x in 0..width {
                let pixel = draw(x, y);
                let offset = (y * width + x) * 4;
                data[offset..offset + 4].copy_from_slice(&pixel);
            }
        }
        RgbaImage {
            data,
            width,
            height,
        }
    }

    #[test]
    fn crops_alpha_content() {
        let mut data = vec![0u8; 4 * 4 * 4];
        for y in 1..3 {
            for x in 1..3 {
                let offset = (y * 4 + x) * 4;
                data[offset] = 255;
                data[offset + 3] = 255;
            }
        }
        let cropped = crop_to_content(&RgbaImage {
            data,
            width: 4,
            height: 4,
        })
        .unwrap();
        assert_eq!(cropped.width, 32);
        assert_eq!(cropped.height, 32);
    }

    #[test]
    fn crops_to_ink_bounding_box_and_pads_to_multiple_of_32() {
        let image = make_rgba(100, 60, |x, y| {
            if (20..60).contains(&x) && (10..40).contains(&y) {
                [0, 0, 0, 255]
            } else {
                [255, 255, 255, 255]
            }
        });
        let cropped = crop_to_content(&image).unwrap();
        assert_eq!(cropped.width % 32, 0);
        assert_eq!(cropped.height % 32, 0);
        assert_eq!(cropped.width, 64);
        assert_eq!(cropped.height, 32);
        assert_eq!(cropped.data[0], 0);
        assert_eq!(cropped.data[cropped.width - 1], 255);
    }

    #[test]
    fn inverts_dark_background_images() {
        let image = make_rgba(64, 32, |x, y| {
            if (8..40).contains(&x) && (8..24).contains(&y) {
                [255, 255, 255, 255]
            } else {
                [0, 0, 0, 255]
            }
        });
        let cropped = crop_to_content(&image).unwrap();
        assert_eq!(cropped.data[0], 0);
        let center = cropped.data[(cropped.height / 2) * cropped.width + cropped.width / 2];
        assert_eq!(center, 255);
    }

    #[test]
    fn rejects_blank_images() {
        let image = make_rgba(64, 32, |_, _| [255, 255, 255, 255]);
        assert!(crop_to_content(&image).is_err());
    }

    #[test]
    fn pads_small_images_to_minimum_dimensions() {
        let image = GrayImage {
            data: vec![255; 8 * 8],
            width: 8,
            height: 8,
        };
        let result = minmax_size(&image, &OcrModelConfig::default());
        assert_eq!(result.width, 32);
        assert_eq!(result.height, 32);
    }
}
