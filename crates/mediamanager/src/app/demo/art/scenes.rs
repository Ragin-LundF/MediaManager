//! The pictures on the invented posters: shapes on a 200 x 300 canvas.

use std::fmt::Write as _;

use gpui_kit::Rgba;

use super::{Random, hex, mix};

type Palette = [Rgba; 5];

const SCENES: [fn(&mut Random, Palette) -> String; 14] =
    [hills, city, road, sea, noir, forest, eye, stairs, moon, cut, window, rings, house, rail];
pub const SCENE_COUNT: usize = SCENES.len();

pub fn paint(scene: usize, random: &mut Random, palette: Palette) -> String {
    SCENES[scene](random, palette)
}

/// Whether the title is readable right on the picture.
pub fn has_room_for_type(scene: usize, on_top: bool) -> bool {
    // Hills, road and sea are quiet at the bottom; the sky of a city or a house is empty.
    if on_top { matches!(scene, 0..=3 | 12) } else { matches!(scene, 0 | 2 | 3) }
}

/// Appends formatted SVG.
macro_rules! draw {
    ($out:expr, $($arg:tt)*) => { let _ = write!($out, $($arg)*); };
}

fn shade([sky, deep, ..]: Palette, amount: f64) -> String {
    #[expect(clippy::cast_possible_truncation, reason = "a share between 0 and 1")]
    hex(mix(sky, deep, amount as f32))
}

fn circle(x: f64, y: f64, radius: f64, fill: &str) -> String {
    format!(r#"<circle cx="{x:.1}" cy="{y:.1}" r="{radius:.1}" fill="{fill}"/>"#)
}

fn rect(x: f64, y: f64, width: f64, height: f64, fill: &str) -> String {
    format!(r#"<rect x="{x:.1}" y="{y:.1}" width="{width:.1}" height="{height:.1}" fill="{fill}"/>"#)
}

fn path(points: &[(f64, f64)], fill: &str) -> String {
    let points: Vec<_> = points.iter().map(|(x, y)| format!("{x:.1} {y:.1}")).collect();
    format!(r#"<path d="M{}Z" fill="{fill}"/>"#, points.join("L"))
}

fn ridge(random: &mut Random, y: f64, height: f64, steps: u32, fill: &str) -> String {
    let step = 200. / f64::from(steps);
    let mut d = format!("M0 300L0 {y:.1}");
    for index in 1..=steps {
        let x = step * f64::from(index);
        let end = y + (random.next() - 0.5) * height;
        let middle = end - height * 0.4 * random.next();
        draw!(d, "Q{:.1} {middle:.1} {x:.1} {end:.1}", x - step / 2.);
    }
    format!(r#"<path d="{d}L200 300Z" fill="{fill}"/>"#)
}

fn figure(x: f64, y: f64, h: f64, fill: &str) -> String {
    let (left, right) = (x - h * 0.15, x + h * 0.15);
    circle(x, y - h * 0.88, h * 0.12, fill)
        + &format!(
            r#"<path d="M{left:.1} {:.1}Q{:.1} {:.1} {x:.1} {:.1}Q{:.1} {:.1} {right:.1} {:.1}L{:.1} {y:.1}H{:.1}L{x:.1} {:.1}L{:.1} {y:.1}H{:.1}Z" fill="{fill}"/>"#,
            y - h * 0.42,
            x - h * 0.17,
            y - h * 0.73,
            y - h * 0.74,
            x + h * 0.17,
            y - h * 0.73,
            y - h * 0.42,
            x + h * 0.1,
            x + h * 0.02,
            y - h * 0.34,
            x - h * 0.02,
            x - h * 0.1,
        )
}

fn hills(random: &mut Random, palette: Palette) -> String {
    let mut out =
        circle(50. + random.next() * 100., 105. + random.next() * 30., 32. + random.next() * 26., &hex(palette[3]));
    for layer in 0..4 {
        let layer = f64::from(layer);
        let fill = shade(palette, 0.28 + layer * 0.24);
        out += &ridge(random, 150. + layer * 34., 46. - layer * 6., 7, &fill);
    }
    out
}

fn city(random: &mut Random, palette: Palette) -> String {
    let mut out = circle(100., 150., 84., &hex(mix(palette[0], palette[2], 0.35)));
    for front in [false, true] {
        let mut x = -6.;
        while x < 200. {
            let width = 14. + random.next() * 22.;
            let height = if front { 40. + random.next() * 85. } else { 90. + random.next() * 110. };
            out += &rect(x, 300. - height, width, height, &shade(palette, if front { 1. } else { 0.55 }));
            let mut y = 306. - height;
            while front && y < 292. {
                let mut light = x + 4.;
                while light < x + width - 4. {
                    if random.next() > 0.72 {
                        out += &rect(light, y, 3., 4., &hex(palette[3]));
                    }
                    light += 7.;
                }
                y += 9.;
            }
            x += width + if front { 1. } else { 3. };
        }
    }
    out
}

fn road(random: &mut Random, palette: Palette) -> String {
    let (x, y) = (80. + random.next() * 40., 165.);
    let mut out = circle(x, y, 46., &hex(palette[3]));
    out += &rect(0., y, 200., 135., &shade(palette, 0.62));
    out += &path(&[(x - 3., y), (x + 3., y), (190., 300.), (10., 300.)], &hex(palette[1]));
    for dash in 0..5 {
        let near = (f64::from(dash) + 0.3) / 5.;
        let far = near + 0.1;
        let at = |t: f64| (x + (100. - x) * t * t, y + 135. * t * t, 5. * t * t);
        let ((x1, y1, w1), (x2, y2, w2)) = (at(near), at(far));
        out += &path(&[(x1 - w1, y1), (x1 + w1, y1), (x2 + w2, y2), (x2 - w2, y2)], &hex(palette[2]));
    }
    out
}

fn sea(random: &mut Random, palette: Palette) -> String {
    let x = 60. + random.next() * 80.;
    let mut out = circle(if x > 100. { x - 52. } else { x + 52. }, 146., 17., &hex(palette[2]));
    out += &path(&[(x, 118.), (x, 176.), (x + 34., 172.)], &hex(palette[3]));
    out += &path(&[(x - 4., 128.), (x - 4., 174.), (x - 26., 172.)], &hex(palette[3]));
    out += &path(&[(x - 32., 178.), (x + 38., 178.), (x + 26., 194.), (x - 20., 194.)], &hex(palette[1]));
    for wave in 0..6 {
        let mut d = format!("M{:.1} {}", -random.next() * 40., 186 + wave * 20);
        for _ in 0..7 {
            draw!(d, "q20 {} 40 0", -13 - wave);
        }
        draw!(out, r#"<path d="{d}V300H0Z" fill="{}"/>"#, shade(palette, 0.2 + f64::from(wave) * 0.15));
    }
    out
}

fn noir(random: &mut Random, palette: Palette) -> String {
    let x = 70. + random.next() * 60.;
    let deep = hex(palette[1]);
    let mut out = circle(x, 140., 86., &hex(palette[3]));
    draw!(
        out,
        r#"<circle cx="{:.1}" cy="145" r="86" fill="none" stroke="{}" stroke-width="1.5"/>"#,
        x + 7.,
        hex(palette[2])
    );
    draw!(
        out,
        r#"<g transform="translate({x:.1} 0)" fill="{deep}"><path d="M-24 138Q-26 98 0 97Q26 98 24 138Q22 160 13 170L15 186Q66 196 78 238V300H-78V238Q-66 196 -15 186L-13 170Q-22 160 -24 138Z"/><path d="M-46 122Q0 104 46 122Q22 126 0 126Q-22 126 -46 122ZM-23 113L-18 80Q0 88 18 80L23 113Z"/></g>"#
    );
    out
}

fn forest(random: &mut Random, palette: Palette) -> String {
    let deep = hex(palette[1]);
    let mut out = rect(0., 0., 200., 300., &hex(mix(palette[0], palette[2], 0.25)));
    for layer in 0..4 {
        for _ in 0..6 - layer {
            let depth = f64::from(layer);
            let (x, width) = (random.next() * 200., 3. + depth * 5. + random.next() * 4.);
            let trunk = [(x, 0.), (x + width, 0.), (x + width + 2., 300.), (x - 2., 300.)];
            out += &path(&trunk, &shade(palette, 0.15 + depth * 0.27));
        }
        if layer == 1 {
            out += &circle(100., 215., 25., &hex(palette[3]));
            out += &figure(100., 236., 34., &deep);
        }
    }
    out + &ridge(random, 262., 16., 7, &deep)
}

fn eye(_: &mut Random, palette: Palette) -> String {
    let mut out = rect(0., 0., 200., 300., &shade(palette, 0.2));
    for ring in (1..=5).rev() {
        let size = f64::from(ring);
        let fill = match ring {
            1 => hex(palette[2]),
            3 | 5 => shade(palette, 0.75),
            _ => hex(palette[0]),
        };
        let (left, right) = (100. - size * 26., 100. + size * 26.);
        draw!(
            out,
            r#"<path d="M{left} 160Q100 {} {right} 160Q100 {} {left} 160Z" fill="{fill}"/>"#,
            160. - size * 34.,
            160. + size * 34.
        );
    }
    out + &circle(100., 160., 17., &hex(palette[3])) + &circle(100., 160., 8., &hex(palette[1]))
}

fn stairs(random: &mut Random, palette: Palette) -> String {
    let as_is = random.next() > 0.5;
    let beam = [(150., 0.), (200., 0.), (200., 300.), (60., 300.)];
    let mut out = path(&beam, &hex(mix(palette[0], palette[2], 0.4)));
    out += &rect(140., 66., 34., 50., &hex(palette[3]));
    for step in 0..9 {
        let step = f64::from(step);
        out += &rect(step * 24., 290. - step * 22., 200., 300., &shade(palette, 1. - step * 0.085));
    }
    out += &figure(84., 224., 40., &hex(palette[2]));
    if as_is { out } else { format!(r#"<g transform="matrix(-1 0 0 1 200 0)">{out}</g>"#) }
}

fn moon(random: &mut Random, palette: Palette) -> String {
    let light = hex(palette[2]);
    let mut out = rect(0., 0., 200., 300., &shade(palette, 0.45));
    for _ in 0..34 {
        out += &circle(random.next() * 200., random.next() * 230., 0.5 + random.next(), &light);
    }
    out += &circle(112., 132., 78., &light);
    for _ in 0..7 {
        let (angle, distance) = (random.next() * 6.3, random.next() * 56.);
        let (x, y) = (112. + angle.cos() * distance, 132. + angle.sin() * distance);
        out += &circle(x, y, 4. + random.next() * 11., &hex(mix(palette[2], palette[0], 0.28)));
    }
    out + &ridge(random, 226., 30., 4, &hex(palette[1])) + &figure(66., 232., 24., &hex(palette[3]))
}

fn cut(random: &mut Random, palette: Palette) -> String {
    let colors = [hex(palette[1]), hex(palette[3]), hex(palette[2]), shade(palette, 0.5)];
    let mut out = String::new();
    for (index, y) in [70., 104., 138., 172., 206.].into_iter().enumerate() {
        let (x, width) = (20. + random.next() * 110., 40. + random.next() * 80.);
        let height = 20. + random.next() * 34.;
        let mut jitter = |most: f64| random.next() * most;
        let paper = [
            (x + jitter(9.), y + jitter(10.)),
            (x + width, y - jitter(9.)),
            (x + width - jitter(12.), y + height),
            (x - jitter(9.), y + height + jitter(9.)),
        ];
        out += &path(&paper, &colors[index % 4]);
    }
    out
}

fn window(random: &mut Random, palette: Palette) -> String {
    let lit = random.below(20);
    let wall = shade(palette, 0.7);
    let mut out = rect(0., 0., 200., 300., &wall);
    for index in 0..20_u32 {
        let (x, y) = (18. + f64::from(index % 4) * 43., 24. + f64::from(index / 4) * 54.);
        let is_lit = lit == index as usize;
        let dark = shade(palette, if random.next() > 0.8 { 0.2 } else { 0.92 });
        out += &rect(x, y, 33., 40., &if is_lit { hex(palette[3]) } else { dark });
        if is_lit {
            out += &figure(x + 16., y + 40., 32., &hex(palette[1]));
        }
        out += &rect(x + 15.7, y, 1.6, 40., &wall);
        out += &rect(x, y + 19.2, 33., 1.6, &wall);
    }
    out
}

fn rings(random: &mut Random, palette: Palette) -> String {
    let x = 100. + (random.next() - 0.5) * 60.;
    let mut out = String::new();
    for ring in (1..=9).rev() {
        let size = f64::from(ring);
        let fill = match ring {
            2 => hex(palette[3]),
            _ if ring % 2 == 1 => hex(palette[1]),
            _ => hex(mix(palette[0], palette[2], 0.15)),
        };
        out += &circle(x + size.sin() * size * 1.8, 150. + size.cos() * size * 1.8, size * 17., &fill);
    }
    out + &figure(x, 166., 26., &hex(palette[2]))
}

fn house(random: &mut Random, palette: Palette) -> String {
    let (deep, spot) = (hex(palette[1]), hex(palette[3]));
    let mut out = circle(32., 152., 17., &hex(palette[2]));
    draw!(out, r#"<path d="M0 236Q100 176 200 226V300H0Z" fill="{}"/>"#, shade(palette, 0.55));
    draw!(
        out,
        r#"<path d="M64 214V150L92 122L120 150V214ZM120 214V166H146V214Z" fill="{deep}"/><path d="M106 134V112H114V144ZM128 158H152L146 148H124Z" fill="{deep}"/>"#
    );
    out += &rect(82., 158., 14., 18., &spot);
    draw!(out, r#"<path d="M82 176L60 262H118L96 176Z" fill="{spot}" opacity=".35"/>"#);
    out + &ridge(random, 262., 20., 7, &deep)
}

fn rail(random: &mut Random, palette: Palette) -> String {
    let mut out = rect(0., 0., 200., 300., &shade(palette, 0.35));
    out += r#"<g transform="rotate(-24 100 150) scale(1.35) translate(-26 -30)">"#;
    for index in 0..9 {
        let x = random.next() * 90. - 30.;
        let (width, height) = (90. + random.next() * 130., 5. + random.next() * 13.);
        let color = [palette[2], palette[3], palette[1], palette[0]][random.below(4)];
        out += &rect(x, 60. + f64::from(index) * 24., width, height, &hex(color));
    }
    out + "</g>" + &circle(146., 96., 20., &hex(palette[2]))
}
