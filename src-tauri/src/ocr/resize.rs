#[derive(Debug, Clone)]
pub struct GrayImage {
    pub data: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeFilter {
    Bilinear,
    Lanczos,
}

fn support(filter: ResizeFilter) -> f64 {
    match filter {
        ResizeFilter::Bilinear => 1.0,
        ResizeFilter::Lanczos => 3.0,
    }
}

fn kernel(filter: ResizeFilter, x: f64) -> f64 {
    let ax = x.abs();
    match filter {
        ResizeFilter::Bilinear => {
            if ax < 1.0 {
                1.0 - ax
            } else {
                0.0
            }
        }
        ResizeFilter::Lanczos => {
            if ax == 0.0 {
                return 1.0;
            }
            if ax >= 3.0 {
                return 0.0;
            }
            let pix = std::f64::consts::PI * x;
            (3.0 * pix.sin() * (pix / 3.0).sin()) / (pix * pix)
        }
    }
}

struct PassPlan {
    start: usize,
    weights: Vec<f64>,
}

fn plan_pass(src_length: usize, dst_length: usize, filter: ResizeFilter) -> Vec<PassPlan> {
    let scale = src_length as f64 / dst_length as f64;
    let filter_scale = if scale < 1.0 { 1.0 } else { scale };
    let support = support(filter) * filter_scale;
    let mut plans = Vec::with_capacity(dst_length);
    for i in 0..dst_length {
        let center = (i as f64 + 0.5) * scale;
        let mut start = (center - support + 0.5).floor() as i64;
        if start < 0 {
            start = 0;
        }
        let mut end = (center + support + 0.5).floor() as i64;
        if end > src_length as i64 {
            end = src_length as i64;
        }
        let (start, end) = if end <= start {
            let clamped = start.max(0).min(src_length as i64 - 1);
            (clamped, clamped + 1)
        } else {
            (start, end)
        };
        let mut weights = Vec::with_capacity((end - start) as usize);
        let mut sum = 0.0;
        for j in start..end {
            let weight = kernel(filter, (j as f64 - center + 0.5) / filter_scale);
            weights.push(weight);
            sum += weight;
        }
        if sum == 0.0 {
            for weight in weights.iter_mut() {
                *weight = 1.0;
            }
            sum = weights.len() as f64;
        }
        for weight in weights.iter_mut() {
            *weight /= sum;
        }
        plans.push(PassPlan {
            start: start as usize,
            weights,
        });
    }
    plans
}

fn clamp_round(value: f64) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

fn resize_horizontal(src: &GrayImage, dst_width: usize, filter: ResizeFilter) -> Vec<f64> {
    let plans = plan_pass(src.width, dst_width, filter);
    let mut dst = vec![0.0f64; dst_width * src.height];
    for row in 0..src.height {
        let src_row = row * src.width;
        let dst_row = row * dst_width;
        for (x, plan) in plans.iter().enumerate() {
            let mut value = 0.0;
            for (j, weight) in plan.weights.iter().enumerate() {
                value += f64::from(src.data[src_row + plan.start + j]) * weight;
            }
            dst[dst_row + x] = value;
        }
    }
    dst
}

fn resize_vertical(
    src: &[f64],
    width: usize,
    src_height: usize,
    dst_height: usize,
    filter: ResizeFilter,
) -> Vec<u8> {
    let plans = plan_pass(src_height, dst_height, filter);
    let mut dst = vec![0u8; width * dst_height];
    for (y, plan) in plans.iter().enumerate() {
        let dst_row = y * width;
        for x in 0..width {
            let mut value = 0.0;
            for (j, weight) in plan.weights.iter().enumerate() {
                value += src[(plan.start + j) * width + x] * weight;
            }
            dst[dst_row + x] = clamp_round(value);
        }
    }
    dst
}

pub fn resize_gray(src: &GrayImage, width: f64, height: f64, filter: ResizeFilter) -> GrayImage {
    let dst_width = (width.round() as usize).max(1);
    let dst_height = (height.round() as usize).max(1);
    if src.width == dst_width && src.height == dst_height {
        return GrayImage {
            data: src.data.clone(),
            width: src.width,
            height: src.height,
        };
    }

    let horizontal_float = resize_horizontal(src, dst_width, filter);
    let horizontal: Vec<u8> = horizontal_float
        .iter()
        .map(|value| clamp_round(*value))
        .collect();

    let horizontal_f64: Vec<f64> = horizontal.iter().map(|value| f64::from(*value)).collect();
    let vertical = resize_vertical(&horizontal_f64, dst_width, src.height, dst_height, filter);

    GrayImage {
        data: vertical,
        width: dst_width,
        height: dst_height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_resize_keeps_pixels() {
        let image = GrayImage {
            data: vec![0, 128, 255, 10],
            width: 2,
            height: 2,
        };
        let resized = resize_gray(&image, 2.0, 2.0, ResizeFilter::Bilinear);
        assert_eq!(resized.data, image.data);
    }

    #[test]
    fn downscale_averages_into_range() {
        let image = GrayImage {
            data: vec![0, 255, 0, 255],
            width: 2,
            height: 2,
        };
        let resized = resize_gray(&image, 1.0, 1.0, ResizeFilter::Bilinear);
        assert_eq!(resized.width, 1);
        assert!(resized.data[0] < 200 && resized.data[0] > 50);
    }

    #[test]
    fn keeps_uniform_images_uniform() {
        let image = GrayImage {
            data: vec![120; 64 * 64],
            width: 64,
            height: 64,
        };
        let result = resize_gray(&image, 32.0, 48.0, ResizeFilter::Lanczos);
        assert_eq!(result.width, 32);
        assert_eq!(result.height, 48);
        assert!(result.data.iter().all(|value| *value == 120));
    }

    #[test]
    fn preserves_a_solid_square_when_downscaling() {
        let (width, height) = (64, 64);
        let mut data = vec![255u8; width * height];
        for y in 16..48 {
            for x in 16..48 {
                data[y * width + x] = 0;
            }
        }
        let result = resize_gray(
            &GrayImage {
                data,
                width,
                height,
            },
            32.0,
            32.0,
            ResizeFilter::Bilinear,
        );
        assert!(result.data[16 * 32 + 16] < 30);
    }
}
