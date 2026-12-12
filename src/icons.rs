//! 트레이 아이콘을 코드로 그린다 (색 원 + 흰색 Wi-Fi 부채꼴). 외부 이미지 파일 불필요.

use crate::monitor::Health;

pub const SIZE: u32 = 32;

fn color(h: Health) -> [u8; 3] {
    match h {
        Health::Ok => [0x22, 0xA5, 0x5B],         // 초록
        Health::Degraded => [0xE8, 0xA3, 0x17],   // 주황
        Health::Down => [0xD9, 0x3A, 0x3A],       // 빨강
        Health::Recovering => [0x2F, 0x7B, 0xE0], // 파랑
        Health::Paused => [0x8A, 0x8F, 0x98],     // 회색
        Health::Error => [0x8E, 0x2D, 0xA8],      // 보라
    }
}

/// (배경 원 커버리지, 글리프 커버리지) - 픽셀 내 4x4 샘플
/// 좌표는 32x32 기준으로 계산하고 `size`에 맞게 축척한다.
fn coverage(px: u32, py: u32, size: u32, cross: bool) -> (f32, f32) {
    let (mut bg, mut fg) = (0u32, 0u32);
    let k = 32.0 / size as f32;
    let c = 16.0;
    for sy in 0..4 {
        for sx in 0..4 {
            let x = (px as f32 + (sx as f32 + 0.5) / 4.0) * k;
            let y = (py as f32 + (sy as f32 + 0.5) / 4.0) * k;
            let dx = x - c;
            let dy = y - c;
            if dx * dx + dy * dy <= (c - 0.5) * (c - 0.5) {
                bg += 1;
            }
            // Wi-Fi 부채꼴: 원점 (16, 24), 위쪽 ±45도
            let ox = x - c;
            let oy = 24.0 - y;
            let r = (ox * ox + oy * oy).sqrt();
            let in_fan = oy > 0.0 && ox.abs() <= oy;
            let on = r <= 2.4
                || (in_fan && (6.0..=8.6).contains(&r))
                || (in_fan && (11.0..=13.6).contains(&r));
            // 끊김 표시: 오른쪽 아래 작은 X 대신 사선
            let slash = cross && ((x - y).abs() <= 1.4) && (7.0..=25.0).contains(&x);
            if on || slash {
                fg += 1;
            }
        }
    }
    (bg as f32 / 16.0, fg as f32 / 16.0)
}

pub fn rgba(h: Health) -> Vec<u8> {
    rgba_sized(h, SIZE)
}

pub fn rgba_sized(h: Health, size: u32) -> Vec<u8> {
    let [r, g, b] = color(h);
    let cross = matches!(h, Health::Down | Health::Error);
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (bg, fg) = coverage(x, y, size, cross);
            let fg = fg.min(bg);
            let mix = |c: u8| (c as f32 * (1.0 - fg) + 255.0 * fg).round() as u8;
            out.extend_from_slice(&[mix(r), mix(g), mix(b), (bg * 255.0).round() as u8]);
        }
    }
    out
}

pub fn icon(h: Health) -> tray_icon::Icon {
    tray_icon::Icon::from_rgba(rgba(h), SIZE, SIZE).expect("valid icon")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_size_and_transparent_corner() {
        let v = rgba(Health::Ok);
        assert_eq!(v.len(), (SIZE * SIZE * 4) as usize);
        assert_eq!(v[3], 0); // 왼쪽 위 모서리 투명
        let center = ((16 * SIZE + 16) * 4) as usize;
        assert_eq!(v[center + 3], 255);
    }
}

#[cfg(test)]
mod dump {
    /// `ICON_DUMP_DIR=... cargo test dump_icons -- --ignored` : 아이콘 RGBA 원본을 파일로 저장 (미리보기용)
    #[test]
    #[ignore]
    fn dump_icons() {
        use crate::monitor::Health::*;
        let dir = std::env::var("ICON_DUMP_DIR").expect("ICON_DUMP_DIR");
        for (n, h) in [("ok", Ok), ("degraded", Degraded), ("down", Down), ("recovering", Recovering), ("paused", Paused), ("error", Error)] {
            std::fs::write(format!("{dir}/{n}.rgba"), super::rgba(h)).unwrap();
        }
        // exe 아이콘(assets/app.ico) 재료
        for s in [16u32, 24, 32, 48, 64, 256] {
            std::fs::write(format!("{dir}/app_{s}.rgba"), super::rgba_sized(Ok, s)).unwrap();
        }
    }
}
