//! Lane R8-UPINV: the thumbnail's camera and pixel steps on invented values (rule 9).

use super::*;

#[test]
fn the_camera_fits_every_corner_inside_the_margin() {
    let (lo, hi) = ([-30.0, -2.0, -6.0], [20.0, 2.0, 5.0]);
    let (vp, _) = camera(lo, hi, WIDTH, HEIGHT).expect("camera");
    for k in 0..8 {
        let p = [0, 1, 2].map(|i| if k & (1 << i) == 0 { lo[i] } else { hi[i] });
        let c = vp.cols;
        let clip: Vec<f32> = (0..4).map(|row| c[0][row] * p[0] + c[1][row] * p[1] + c[2][row] * p[2] + c[3][row]).collect();
        assert!(clip[3] > 0.0, "corner {k} behind the camera");
        let (x, y) = (clip[0] / clip[3], clip[1] / clip[3]);
        assert!(x.abs() <= 1.0 + 1e-4 && y.abs() <= 1.0 + 1e-4, "corner {k} at ({x}, {y})");
    }
}

#[test]
fn the_camera_refuses_an_empty_box() {
    assert!(camera([1.0; 3], [0.0; 3], WIDTH, HEIGHT).is_none());
    assert!(camera([0.0; 3], [f32::NAN; 3], WIDTH, HEIGHT).is_none());
    assert!(camera([0.0; 3], [1.0; 3], 0, HEIGHT).is_none());
}

#[test]
fn halves_decode_by_the_public_layout() {
    assert_eq!(half_to_f32(0x3c00), 1.0);
    assert_eq!(half_to_f32(0xc000), -2.0);
    assert_eq!(half_to_f32(0x0000), 0.0);
    assert_eq!(half_to_f32(0x3800), 0.5);
}

#[test]
fn downsampling_averages_alpha_and_keeps_premultiplied_colour() {
    // 2 x 2 -> 1 x 1: two opaque white texels and two empty ones.
    let px = [[1.0, 1.0, 1.0, 1.0], [0.0; 4], [1.0, 1.0, 1.0, 1.0], [0.0; 4]];
    let t = downsample(&px, 2, 2, 2);
    assert_eq!((t.width, t.height), (1, 1));
    // Half coverage: alpha 128; white premultiplied by a half is 127.5, which lands on 127 or 128.
    assert_eq!(t.rgba[3], 128);
    assert!(t.rgba[..3].iter().all(|&c| (127..=128).contains(&c)), "{:?}", t.rgba);
    assert_eq!(t.covered(), 1);
}

#[test]
fn blit_scales_and_clips() {
    let t = Thumb { width: 1, height: 1, rgba: vec![255, 0, 0, 255] };
    let mut dst = vec![0u8; 4 * 4 * 4];
    blit(&mut dst, 4, 4, &t, 3, 3, 2, 2);
    assert_eq!(&dst[(3 * 4 + 3) * 4..(3 * 4 + 3) * 4 + 4], &[255, 0, 0, 255]);
    assert_eq!(dst.iter().filter(|&&b| b == 255).count(), 2); // one texel inside: red and alpha
}

#[test]
fn a_gun_long_in_y_is_framed_across_too() {
    let (lo, hi) = ([-2.0, -30.0, -6.0], [2.0, 20.0, 5.0]);
    let (vp, _) = camera(lo, hi, WIDTH, HEIGHT).expect("camera");
    let c = vp.cols;
    let ndc_x = |p: [f32; 3]| {
        let x = c[0][0] * p[0] + c[1][0] * p[1] + c[2][0] * p[2] + c[3][0];
        let w = c[0][3] * p[0] + c[1][3] * p[1] + c[2][3] * p[2] + c[3][3];
        x / w
    };
    // The long axis spreads across the picture, not along the view.
    let spread = (ndc_x([0.0, 20.0, 0.0]) - ndc_x([0.0, -30.0, 0.0])).abs();
    assert!(spread > 1.0, "spread {spread}");
}
