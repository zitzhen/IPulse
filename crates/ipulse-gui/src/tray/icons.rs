use ipulse_core::engine::EngineHealth;

pub const ICON_SIZE: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayIconTone {
    Ok,
    Syncing,
    Paused,
    Error,
}

impl From<EngineHealth> for TrayIconTone {
    fn from(health: EngineHealth) -> Self {
        match health {
            EngineHealth::Synced | EngineHealth::Idle => Self::Ok,
            EngineHealth::Syncing => Self::Syncing,
            EngineHealth::Paused => Self::Paused,
            EngineHealth::Error => Self::Error,
        }
    }
}

fn tone_rgb(tone: TrayIconTone) -> (u8, u8, u8) {
    match tone {
        TrayIconTone::Ok => (0x22, 0xC5, 0x5E),      // Live emerald
        TrayIconTone::Syncing => (0xD9, 0x54, 0x1E), // Functional amber
        TrayIconTone::Paused => (0x8A, 0x8F, 0x98),  // Neutral slate
        TrayIconTone::Error => (0xEF, 0x44, 0x44),   // Alert red
    }
}

/// Generate a crisp 24x24 RGBA pulse-ring + status-LED icon with smooth antialiasing.
pub fn render_rgba(tone: TrayIconTone) -> Vec<u8> {
    let (r, g, b) = tone_rgb(tone);
    let mut buf = vec![0u8; ICON_SIZE * ICON_SIZE * 4];
    let center = (ICON_SIZE as f32 - 1.0) / 2.0;

    for y in 0..ICON_SIZE {
        for x in 0..ICON_SIZE {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();

            // Outer concentric pulse ring (radius ~8.8..10.4) + solid center dot (radius <= 4.4)
            let ring_alpha = smooth_band(dist, 8.2, 10.4, 0.9);
            let dot_alpha = smooth_step(4.6, 3.6, dist);
            let alpha = ring_alpha.max(dot_alpha).clamp(0.0, 1.0);

            let idx = (y * ICON_SIZE + x) * 4;
            if alpha > 0.01 {
                // Dark backing rim for contrast on both light and dark taskbars
                let is_center = dot_alpha > ring_alpha;
                let (pr, pg, pb) = if is_center {
                    (r, g, b)
                } else {
                    (
                        ((r as u16 * 3 + 255) / 4) as u8,
                        ((g as u16 * 3 + 255) / 4) as u8,
                        ((b as u16 * 3 + 255) / 4) as u8,
                    )
                };
                buf[idx] = pr;
                buf[idx + 1] = pg;
                buf[idx + 2] = pb;
                buf[idx + 3] = (alpha * 255.0).round() as u8;
            }
        }
    }
    buf
}

/// Convert RGBA icon buffer to network-byte-order ARGB32 required by Linux StatusNotifierItem (`ksni`).
#[cfg(target_os = "linux")]
pub fn render_argb32(tone: TrayIconTone) -> Vec<u8> {
    let rgba = render_rgba(tone);
    let mut argb = Vec::with_capacity(rgba.len());
    for px in rgba.chunks_exact(4) {
        argb.push(px[3]);
        argb.push(px[0]);
        argb.push(px[1]);
        argb.push(px[2]);
    }
    argb
}

fn smooth_step(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn smooth_band(dist: f32, inner: f32, outer: f32, feather: f32) -> f32 {
    let up = smooth_step(inner - feather, inner, dist);
    let down = smooth_step(outer + feather, outer, dist);
    up * down
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_rgba_has_expected_dimensions_and_visible_pixels() {
        let data = render_rgba(TrayIconTone::Ok);
        assert_eq!(data.len(), ICON_SIZE * ICON_SIZE * 4);
        assert!(data.chunks_exact(4).any(|px| px[3] > 200));
    }
}
