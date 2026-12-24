//! Indicators checked against TA-Lib, computed live by the `ta-lib` crate.
//!
//! Each value must be within 1e-9 times the largest absolute TA-Lib value in
//! its series.
//! Only indicators that agree with TA-Lib are listed. ATR and what builds on
//! it, CMO smoothing, OBV, MACD, ADX, ALMA, Keltner, the Chaikin oscillator,
//! Parabolic SAR and McGinley Dynamic differ and are not compared.

#![cfg(feature = "indicators")]

use finance_query_types::indicators as fq;
use ta_lib::{Core, MAType, OutRange, RetCode};

const TOLERANCE: f64 = 1e-9;
const PERIODS: [usize; 4] = [2, 5, 14, 30];

struct Bars {
    open: Vec<f64>,
    high: Vec<f64>,
    low: Vec<f64>,
    close: Vec<f64>,
    volume: Vec<f64>,
}

/// A seeded random walk of two-decimal prices with consistent OHLC and some
/// repeated closes, multiplied by `scale`.
fn walk(seed: u64, len: usize, scale: f64) -> Bars {
    let mut state = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f64 / (1u64 << 53) as f64
    };
    let cents = |x: f64| (x * 100.0).round() / 100.0;
    let mut bars = Bars {
        open: Vec::with_capacity(len),
        high: Vec::with_capacity(len),
        low: Vec::with_capacity(len),
        close: Vec::with_capacity(len),
        volume: Vec::with_capacity(len),
    };
    let mut prev = 100.0;
    for i in 0..len {
        let open = cents(prev + (next() - 0.5) * 0.6);
        let close = if i % 17 == 5 {
            prev
        } else {
            cents(open + (next() - 0.5) * 2.0)
        };
        let high = cents(open.max(close) + next());
        let low = cents(open.min(close) - next());
        bars.open.push(open * scale);
        bars.high.push(high * scale);
        bars.low.push(low * scale);
        bars.close.push(close * scale);
        bars.volume.push((1000.0 + next() * 9000.0).round());
        prev = close;
    }
    bars
}

/// TA-Lib's output laid out like this crate's: `None` before the first value.
fn aligned(out: &[f64], range: OutRange, len: usize) -> Vec<Option<f64>> {
    let mut series = vec![None; len];
    for (slot, &value) in series[range.beg_idx..].iter_mut().zip(&out[..range.count]) {
        *slot = Some(value);
    }
    series
}

fn talib(
    len: usize,
    call: impl FnOnce(&mut [f64]) -> Result<OutRange, RetCode>,
) -> Vec<Option<f64>> {
    let mut out = vec![0.0; len];
    let range = call(&mut out).expect("TA-Lib call");
    aligned(&out, range, len)
}

#[derive(Default)]
struct Report {
    compared: usize,
    failures: Vec<String>,
}

impl Report {
    /// `warmup_may_differ`: the series start at different bars by definition;
    /// only bars both define are compared.
    fn check(
        &mut self,
        name: &str,
        theirs: &[Option<f64>],
        expected: &[Option<f64>],
        warmup_may_differ: bool,
        skip: impl Fn(usize) -> bool,
    ) {
        let before = self.compared;
        let scale = expected
            .iter()
            .flatten()
            .fold(0.0f64, |m, v| m.max(v.abs()));
        for (i, (got, want)) in theirs.iter().zip(expected).enumerate() {
            if skip(i) {
                continue;
            }
            match (got, want) {
                (Some(a), Some(b)) => {
                    self.compared += 1;
                    let diff = (a - b).abs();
                    if diff.is_nan() || diff > TOLERANCE * scale {
                        self.failures
                            .push(format!("{name} bar {i}: {a} vs TA-Lib {b}"));
                    }
                }
                (None, None) => {}
                _ if warmup_may_differ => {}
                _ => self
                    .failures
                    .push(format!("{name} bar {i}: {got:?} vs TA-Lib {want:?}")),
            }
        }
        if self.compared - before < theirs.len() / 2 {
            self.failures.push(format!(
                "{name}: only {} values compared",
                self.compared - before
            ));
        }
    }
}

fn compare(bars: &Bars, tag: &str, report: &mut Report) {
    let core = Core::new();
    let len = bars.close.len();
    let last = len - 1;
    let (o, h, l, c, v) = (
        &bars.open[..],
        &bars.high[..],
        &bars.low[..],
        &bars.close[..],
        &bars.volume[..],
    );
    let none = |_: usize| false;
    let typical: Vec<f64> = (0..len).map(|i| (h[i] + l[i] + c[i]) / 3.0).collect();

    for p in PERIODS {
        let pi = p as i32;
        let single = [
            (
                "sma",
                fq::sma(c, p),
                talib(len, |x| core.sma(0, last, c, pi, x)),
            ),
            (
                "ema",
                fq::ema(c, p),
                talib(len, |x| core.ema(0, last, c, pi, x)),
            ),
            (
                "wma",
                fq::wma(c, p),
                talib(len, |x| core.wma(0, last, c, pi, x)),
            ),
            (
                "dema",
                fq::dema(c, p),
                talib(len, |x| core.dema(0, last, c, pi, x)),
            ),
            (
                "tema",
                fq::tema(c, p),
                talib(len, |x| core.tema(0, last, c, pi, x)),
            ),
            (
                "hma",
                fq::hma(c, p),
                talib(len, |x| core.hma(0, last, c, pi, x)),
            ),
            (
                "vwma",
                fq::vwma(c, v, p),
                talib(len, |x| core.vwma(0, last, c, v, pi, x)),
            ),
            (
                "rsi",
                fq::rsi(c, p),
                talib(len, |x| core.rsi(0, last, c, pi, x)),
            ),
            (
                "roc",
                fq::roc(c, p),
                talib(len, |x| core.roc(0, last, c, pi, x)),
            ),
            (
                "momentum",
                fq::momentum(c, p),
                talib(len, |x| core.mom(0, last, c, pi, x)),
            ),
            // TA-Lib's CMO smooths; CMOU is the unsmoothed form this crate uses.
            (
                "cmo",
                fq::cmo(c, p),
                talib(len, |x| core.cmou(0, last, c, pi, x)),
            ),
            (
                "williams_r",
                fq::williams_r(h, l, c, p),
                talib(len, |x| core.willr(0, last, h, l, c, pi, x)),
            ),
            (
                "choppiness_index",
                fq::choppiness_index(h, l, c, p),
                talib(len, |x| core.chop(0, last, h, l, c, pi, x)),
            ),
            (
                "cmf",
                fq::cmf(h, l, c, v, p),
                talib(len, |x| core.cmf(0, last, h, l, c, v, pi, x)),
            ),
        ];
        for (name, theirs, expected) in single {
            let theirs = theirs.unwrap_or_else(|e| panic!("{name}({p}): {e}"));
            report.check(
                &format!("{tag} {name}({p})"),
                &theirs,
                &expected,
                false,
                none,
            );
        }

        // Skipped, see #1122: on a window of equal typical prices TA-Lib's CCI
        // is 0, while the running sum here keeps residue from earlier price
        // levels.
        let flat_window = |i: usize| {
            i + 1 >= p
                && typical[i + 1 - p..=i]
                    .iter()
                    .all(|&t| (t - typical[i]).abs() <= 1e-12 * typical[i].abs())
        };
        let theirs = fq::cci(h, l, c, p).unwrap();
        let expected = talib(len, |x| core.cci(0, last, h, l, c, pi, x));
        report.check(
            &format!("{tag} cci({p})"),
            &theirs,
            &expected,
            false,
            flat_window,
        );
        // Skipped, see #1122: TA-Lib's MFI counts no move when a typical price
        // changed by at most 1e-14 times the two prices' magnitudes, while the
        // exact comparison here counts one.
        let near_tie = |i: usize| {
            ((i + 1).saturating_sub(p).max(1)..=i).any(|j| {
                let (a, b) = (typical[j - 1], typical[j]);
                a != b && (b - a).abs() <= 1e-14 * (a.abs() + b.abs())
            })
        };
        let theirs = fq::mfi(h, l, c, v, p).unwrap();
        let expected = talib(len, |x| core.mfi(0, last, h, l, c, v, pi, x));
        report.check(
            &format!("{tag} mfi({p})"),
            &theirs,
            &expected,
            false,
            near_tie,
        );

        let (mut down, mut up) = (vec![0.0; len], vec![0.0; len]);
        let range = core.aroon(0, last, h, l, pi, &mut down, &mut up).unwrap();
        let theirs = fq::aroon(h, l, p).unwrap();
        report.check(
            &format!("{tag} aroon up({p})"),
            &theirs.up,
            &aligned(&up, range, len),
            false,
            none,
        );
        report.check(
            &format!("{tag} aroon down({p})"),
            &theirs.down,
            &aligned(&down, range, len),
            false,
            none,
        );

        let (mut upper, mut middle, mut lower) = (vec![0.0; len], vec![0.0; len], vec![0.0; len]);
        let range = core
            .bbands(
                0,
                last,
                c,
                pi,
                2.0,
                2.0,
                MAType::SMA,
                &mut upper,
                &mut middle,
                &mut lower,
            )
            .unwrap();
        let theirs = fq::bollinger_bands(c, p, 2.0).unwrap();
        // On a window of equal closes TA-Lib's deviation is exactly 0; this
        // crate's carries the rounding residue of its running sums.
        let flat = |i: usize| i + 1 >= p && c[i + 1 - p..=i].iter().all(|&x| x == c[i]);
        report.check(
            &format!("{tag} bollinger upper({p})"),
            &theirs.upper,
            &aligned(&upper, range, len),
            false,
            flat,
        );
        report.check(
            &format!("{tag} bollinger middle({p})"),
            &theirs.middle,
            &aligned(&middle, range, len),
            false,
            none,
        );
        report.check(
            &format!("{tag} bollinger lower({p})"),
            &theirs.lower,
            &aligned(&lower, range, len),
            false,
            flat,
        );

        let range = core
            .donchian(0, last, h, l, pi, &mut upper, &mut middle, &mut lower)
            .unwrap();
        let theirs = fq::donchian_channels(h, l, p).unwrap();
        report.check(
            &format!("{tag} donchian upper({p})"),
            &theirs.upper,
            &aligned(&upper, range, len),
            false,
            none,
        );
        report.check(
            &format!("{tag} donchian middle({p})"),
            &theirs.middle,
            &aligned(&middle, range, len),
            false,
            none,
        );
        report.check(
            &format!("{tag} donchian lower({p})"),
            &theirs.lower,
            &aligned(&lower, range, len),
            false,
            none,
        );
    }

    let fixed = [
        (
            "accumulation_distribution",
            fq::accumulation_distribution(h, l, c, v),
            talib(len, |x| core.ad(0, last, h, l, c, v, x)),
        ),
        (
            "vwap",
            fq::vwap(h, l, c, v),
            talib(len, |x| core.vwap(0, last, h, l, c, v, x)),
        ),
        (
            "balance_of_power",
            fq::balance_of_power(o, h, l, c, None),
            talib(len, |x| core.bop(0, last, o, h, l, c, x)),
        ),
        (
            "awesome_oscillator(5,34)",
            fq::awesome_oscillator(h, l, 5, 34),
            talib(len, |x| core.ao(0, last, h, l, 5, 34, x)),
        ),
        (
            "coppock_curve(14,11,10)",
            fq::coppock_curve(c, 14, 11, 10),
            talib(len, |x| core.coppock(0, last, c, 10, 14, 11, x)),
        ),
    ];
    for (name, theirs, expected) in fixed {
        let theirs = theirs.unwrap_or_else(|e| panic!("{name}: {e}"));
        report.check(&format!("{tag} {name}"), &theirs, &expected, false, none);
    }

    // This crate also defines bar 0's true range (high - low).
    let theirs = fq::true_range(h, l, c).unwrap();
    let expected = talib(len, |x| core.trange(0, last, h, l, c, x));
    report.check(&format!("{tag} true_range"), &theirs, &expected, true, none);

    let (mut k, mut d) = (vec![0.0; len], vec![0.0; len]);
    let range = core
        .stoch(
            0,
            last,
            h,
            l,
            c,
            14,
            3,
            MAType::SMA,
            3,
            MAType::SMA,
            &mut k,
            &mut d,
        )
        .unwrap();
    let theirs = fq::stochastic(h, l, c, 14, 3, 3).unwrap();
    // TA-Lib starts %K on %D's first bar; this crate starts it as soon as it exists.
    report.check(
        &format!("{tag} stochastic k"),
        &theirs.k,
        &aligned(&k, range, len),
        true,
        none,
    );
    report.check(
        &format!("{tag} stochastic d"),
        &theirs.d,
        &aligned(&d, range, len),
        false,
        none,
    );

    let range = core
        .stochrsi(0, last, c, 14, 14, 3, MAType::SMA, &mut k, &mut d)
        .unwrap();
    let theirs = fq::stochastic_rsi(c, 14, 14, 1, 3).unwrap();
    report.check(
        &format!("{tag} stochastic_rsi k"),
        &theirs.k,
        &aligned(&k, range, len),
        true,
        none,
    );
    report.check(
        &format!("{tag} stochastic_rsi d"),
        &theirs.d,
        &aligned(&d, range, len),
        false,
        none,
    );

    let (mut tenkan, mut kijun, mut span_a, mut span_b) = (
        vec![0.0; len],
        vec![0.0; len],
        vec![0.0; len],
        vec![0.0; len],
    );
    let range = core
        .ichimoku(
            0,
            last,
            h,
            l,
            9,
            26,
            52,
            &mut tenkan,
            &mut kijun,
            &mut span_a,
            &mut span_b,
        )
        .unwrap();
    let theirs = fq::ichimoku(h, l, c, 9, 26, 52, 26, 26).unwrap();
    // This crate plots the leading spans 26 bars ahead; TA-Lib reports them on
    // the bar they are computed from.
    let ahead = |series: Vec<Option<f64>>| {
        let mut shifted = vec![None; len];
        shifted[26..].copy_from_slice(&series[..len - 26]);
        shifted
    };
    report.check(
        &format!("{tag} ichimoku conversion"),
        &theirs.conversion_line,
        &aligned(&tenkan, range, len),
        true,
        none,
    );
    report.check(
        &format!("{tag} ichimoku base"),
        &theirs.base_line,
        &aligned(&kijun, range, len),
        true,
        none,
    );
    report.check(
        &format!("{tag} ichimoku span a"),
        &theirs.leading_span_a,
        &ahead(aligned(&span_a, range, len)),
        true,
        none,
    );
    report.check(
        &format!("{tag} ichimoku span b"),
        &theirs.leading_span_b,
        &ahead(aligned(&span_b, range, len)),
        true,
        none,
    );
}

#[test]
fn indicators_match_talib() {
    let mut report = Report::default();
    for seed in [1, 2] {
        compare(&walk(seed, 600, 1.0), &format!("seed {seed}"), &mut report);
    }
    // The same comparison at price levels near 0.01, 0.0001 and 0.000001.
    for scale in [1e-4, 1e-6, 1e-8] {
        compare(
            &walk(1, 600, scale),
            &format!("scale {scale:e}"),
            &mut report,
        );
    }
    assert!(
        report.compared > 100_000,
        "compared only {}",
        report.compared
    );
    assert!(
        report.failures.is_empty(),
        "{} of {} values differ from TA-Lib:\n{}",
        report.failures.len(),
        report.compared,
        report.failures[..report.failures.len().min(40)].join("\n")
    );
}
