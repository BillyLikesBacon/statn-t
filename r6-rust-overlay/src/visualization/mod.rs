use crate::analysis::KNOWN_HIT_REGIONS;
use crate::models::CanonicalDamageEvent;
use image::{Rgb, RgbImage};
use std::collections::HashMap;
use std::path::Path;

pub fn generate_bodymap(
    output_path: &Path,
    damage_received: &[&CanonicalDamageEvent],
) -> Result<(), image::ImageError> {
    let width = 400u32;
    let height = 520u32;
    let mut img = RgbImage::from_pixel(width, height, Rgb([242, 244, 247]));

    let mut region_damage: HashMap<String, f64> = HashMap::new();
    let mut headshots = 0usize;
    let mut total_recorded_loss = 0.0f64;

    for ev in damage_received {
        if let Some(d) = ev.damage {
            total_recorded_loss += d;
        }
        if ev.inferred_headshot {
            headshots += 1;
            continue;
        }
        if let Some(ref reg) = ev.hit_region {
            let key = reg.to_lowercase();
            if KNOWN_HIT_REGIONS.contains(&key.as_str()) {
                *region_damage.entry(key).or_insert(0.0) += ev.damage.unwrap_or(0.0);
            }
        }
    }

    let color_for = |dmg: f64, is_hs: bool| -> Rgb<u8> {
        if is_hs {
            Rgb([210, 45, 45])
        } else if dmg > 60.0 {
            Rgb([220, 90, 50])
        } else if dmg > 20.0 {
            Rgb([235, 165, 65])
        } else if dmg > 0.0 {
            Rgb([240, 210, 110])
        } else {
            Rgb([195, 202, 212])
        }
    };

    // Draw simple front-facing human silhouette regions
    let regions: &[(&str, u32, u32, u32, u32)] = &[
        ("head", 175, 40, 50, 50),
        ("upper_torso", 150, 100, 100, 75),
        ("lower_torso", 155, 180, 90, 55),
        ("pelvis", 160, 240, 80, 40),
        ("right_arm", 105, 105, 38, 120),
        ("left_arm", 257, 105, 38, 120),
        ("right_thigh", 155, 285, 40, 95),
        ("left_thigh", 205, 285, 40, 95),
        ("right_foot", 155, 385, 40, 85),
        ("left_foot", 205, 385, 40, 85),
    ];

    for &(name, rx, ry, rw, rh) in regions {
        let dmg = region_damage.get(name).copied().unwrap_or(0.0);
        let is_hs = name == "head" && headshots > 0;
        let fill = color_for(dmg, is_hs);
        draw_rect(&mut img, rx, ry, rw, rh, fill, Rgb([70, 78, 90]));
    }

    // Bottom status bar indicating total recorded health loss vs ordinary damage
    let bar_color = if total_recorded_loss > 0.0 {
        Rgb([60, 120, 180])
    } else {
        Rgb([180, 185, 195])
    };
    draw_rect(&mut img, 20, 488, 360, 16, bar_color, Rgb([70, 78, 90]));

    if let Some(parent) = output_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    img.save(output_path)
}

fn draw_rect(img: &mut RgbImage, x: u32, y: u32, w: u32, h: u32, fill: Rgb<u8>, border: Rgb<u8>) {
    for dy in 0..h {
        for dx in 0..w {
            let px = x + dx;
            let py = y + dy;
            if px < img.width() && py < img.height() {
                let is_border = dx == 0 || dy == 0 || dx == w - 1 || dy == h - 1;
                img.put_pixel(px, py, if is_border { border } else { fill });
            }
        }
    }
}
