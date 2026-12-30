//! Chance that is the same every time, and what it makes of the power of a rider.

/// Watts by which legs miss what is asked of them, in a share of the threshold power. They wander over half a minute, are
/// never quite even from second to second and give in for a moment now and then: the more is asked, the more.
pub fn legs(seconds: f64, asked: f64) -> f64 {
    let wander = 6. * smooth_noise(4, seconds / 41.) + 3. * smooth_noise(5, seconds / 17.);
    let uneven = 6. * noise(0, seconds as i64);
    // in every fifth of the spans of a minute and more there is a dip
    let span = (seconds / 70.).floor();
    let [is, at, deep] = [6, 7, 8].map(|channel| noise(channel, span as i64));
    let away = (seconds - 70. * (span + 0.5 + 0.3 * at)) / 4.;
    let dip = if is > 0.6 {
        (11. + 3. * deep) * (-away * away).exp()
    } else {
        0.
    };
    (0.6 + 0.7 * asked) * (wander + uneven - dip)
}

/// A number from -1 to 1 that is always the same for a channel and a second.
pub fn noise(channel: u32, i: i64) -> f64 {
    let mut n = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ u64::from(channel) << 32;
    n = (n ^ n >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    n = (n ^ n >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((n ^ n >> 31) >> 11) as f64 / (1_u64 << 52) as f64 - 1.
}

/// The same as a smooth curve.
pub fn smooth_noise(channel: u32, x: f64) -> f64 {
    let (i, share) = (x.floor(), x.fract());
    let share = share * share * (3. - 2. * share);
    let [a, b] = [0, 1].map(|k| noise(channel, i as i64 + k));
    a + (b - a) * share
}
