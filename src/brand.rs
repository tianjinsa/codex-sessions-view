//! One resolution-independent mark for Explorer, the taskbar and the sidebar.

fn sample(x: f32, y: f32) -> Option<[u32; 3]> {
    if (x - 32.).abs() + 1.85 * (y - 19.).abs() < 31. {
        let chevron =
            (20.0..=33.0).contains(&x) && ((y - 19.).abs() - 0.6 * (32. - x)).abs() < 1.95;
        let cursor = (34.0..=45.0).contains(&x) && (y - 25.).abs() < 1.65;
        return Some(if chevron || cursor {
            [255, 255, 255]
        } else {
            [74, 89, 245]
        });
    }
    if (x - 32.).abs() + 1.85 * (y - 32.).abs() < 31. {
        return Some([123, 146, 255]);
    }
    if (x - 32.).abs() + 1.85 * (y - 45.).abs() < 31. {
        return Some([55, 68, 196]);
    }
    None
}

pub fn rgba(size: u32) -> Vec<u8> {
    let scale = 64. / (size * 4) as f32;
    let mut bytes = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let mut channels = [0; 3];
            let mut hits = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    if let Some(pixel) = sample(
                        ((x * 4 + sx) as f32 + 0.5) * scale,
                        ((y * 4 + sy) as f32 + 0.5) * scale,
                    ) {
                        for i in 0..3 {
                            channels[i] += pixel[i];
                        }
                        hits += 1;
                    }
                }
            }
            bytes.extend(channels.map(|c| (c / hits.max(1)) as u8));
            bytes.push((255 * hits / 16) as u8);
        }
    }
    bytes
}
