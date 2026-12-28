//! engine/indicators.rs — indicadores técnicos estándar escritos desde cero.
//! Todos devuelven Vec<f64> alineado con las barras (los primeros valores = NaN).

use super::types::Bar;

fn _nan_vec(n: usize) -> Vec<f64> { vec![f64::NAN; n] }

pub fn sma(values: &[f64], period: usize) -> Vec<f64> {
    let mut out = _nan_vec(values.len());
    if period == 0 || values.len() < period { return out }
    let mut sum: f64 = values[..period].iter().sum();
    out[period - 1] = sum / period as f64;
    for i in period..values.len() {
        sum += values[i] - values[i - period];
        out[i] = sum / period as f64;
    }
    out
}

pub fn ema(values: &[f64], period: usize) -> Vec<f64> {
    let mut out = _nan_vec(values.len());
    if period == 0 || values.len() < period { return out }
    let k = 2.0 / (period as f64 + 1.0);
    let mut avg: f64 = values[..period].iter().sum::<f64>() / period as f64;
    out[period - 1] = avg;
    for i in period..values.len() {
        avg = values[i] * k + avg * (1.0 - k);
        out[i] = avg;
    }
    out
}

#[cfg(test)]
pub fn rsi(values: &[f64], period: usize) -> Vec<f64> {
    let mut out = _nan_vec(values.len());
    if period == 0 || values.len() <= period { return out }
    let mut gain = 0.0; let mut loss = 0.0;
    for i in 1..=period {
        let d = values[i] - values[i - 1];
        if d > 0.0 { gain += d } else { loss -= d }
    }
    let mut ag = gain / period as f64;
    let mut al = loss / period as f64;
    out[period] = 100.0 - 100.0 / (1.0 + if al == 0.0 { f64::INFINITY } else { ag / al });
    for i in period + 1..values.len() {
        let d = values[i] - values[i - 1];
        ag = (ag * (period as f64 - 1.0) + d.max(0.0)) / period as f64;
        al = (al * (period as f64 - 1.0) + (-d).max(0.0)) / period as f64;
        out[i] = 100.0 - 100.0 / (1.0 + if al == 0.0 { f64::INFINITY } else { ag / al });
    }
    out
}

pub fn atr(bars: &[Bar], period: usize) -> Vec<f64> {
    let mut out = _nan_vec(bars.len());
    if period == 0 || bars.len() <= period { return out }
    let mut sum = 0.0;
    for i in 1..=period {
        sum += true_range(bars[i - 1], bars[i]);
    }
    let mut a = sum / period as f64;
    out[period] = a;
    for i in period + 1..bars.len() {
        a = (a * (period as f64 - 1.0) + true_range(bars[i - 1], bars[i])) / period as f64;
        out[i] = a;
    }
    out
}

fn true_range(prev: Bar, cur: Bar) -> f64 {
    let hl = cur.high - cur.low;
    let hc = (cur.high - prev.close).abs();
    let lc = (cur.low - prev.close).abs();
    hl.max(hc).max(lc)
}

#[cfg(test)]
pub fn highest(values: &[f64], period: usize, from: usize) -> f64 {
    if period == 0 || from < period { return f64::NAN }
    let start = from - period + 1;
    let mut it = values[start..=from].iter();
    let mut mx = *it.next().unwrap();
    for v in it { if *v > mx { mx = *v } }
    mx
}

#[cfg(test)]
pub fn lowest(values: &[f64], period: usize, from: usize) -> f64 {
    if period == 0 || from < period { return f64::NAN }
    let start = from - period + 1;
    let mut it = values[start..=from].iter();
    let mut mn = *it.next().unwrap();
    for v in it { if *v < mn { mn = *v } }
    mn
}

/// MACD: línea = EMA rápida − EMA lenta; señal = EMA de la línea MACD.
/// Devuelve (línea, señal, histograma), alineados con las barras y con NaN
/// durante el calentamiento. La EMA se siembra con la media simple de su
/// periodo, igual que `ema`: la línea existe desde la barra `slow-1` y la
/// señal desde `slow+signal-2`.
#[cfg(test)]
pub fn macd(values: &[f64], fast: usize, slow: usize, signal: usize) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let n = values.len();
    let mut linea = _nan_vec(n);
    let mut senal = _nan_vec(n);
    let mut hist = _nan_vec(n);
    if fast == 0 || slow == 0 || signal == 0 || fast >= slow || n < slow {
        return (linea, senal, hist);
    }
    let ema_fast = ema(values, fast);
    let ema_slow = ema(values, slow);
    for i in 0..n {
        if !ema_fast[i].is_nan() && !ema_slow[i].is_nan() {
            linea[i] = ema_fast[i] - ema_slow[i];
        }
    }
    // EMA de la línea MACD sobre sus valores ya definidos, misma siembra.
    let inicio = slow - 1;
    if n >= inicio + signal {
        let k = 2.0 / (signal as f64 + 1.0);
        let mut avg: f64 = linea[inicio..inicio + signal].iter().sum::<f64>() / signal as f64;
        senal[inicio + signal - 1] = avg;
        for i in inicio + signal..n {
            avg = linea[i] * k + avg * (1.0 - k);
            senal[i] = avg;
        }
    }
    for i in 0..n {
        if !linea[i].is_nan() && !senal[i].is_nan() {
            hist[i] = linea[i] - senal[i];
        }
    }
    (linea, senal, hist)
}

/// CCI (Commodity Channel Index) sobre el precio típico (H+L+C)/3:
/// (típico − media del periodo) / (0,015 × desviación media del periodo).
/// NaN durante el calentamiento y si la desviación media es cero.
#[cfg(test)]
pub fn cci(bars: &[Bar], period: usize) -> Vec<f64> {
    let n = bars.len();
    let mut out = _nan_vec(n);
    if period == 0 || n < period { return out }
    let tipico: Vec<f64> = bars.iter().map(|b| (b.high + b.low + b.close) / 3.0).collect();
    for i in period - 1..n {
        let ventana = &tipico[i + 1 - period..=i];
        let media = ventana.iter().sum::<f64>() / period as f64;
        let desviacion = ventana.iter().map(|v| (v - media).abs()).sum::<f64>() / period as f64;
        if desviacion > 1e-12 {
            out[i] = (tipico[i] - media) / (0.015 * desviacion);
        }
    }
    out
}

/// cruces con lookback de 2 barras
#[cfg(test)]
pub fn crosses_above(value: &Vec<f64>, level_fn: &dyn Fn(usize) -> f64, i: usize) -> bool {
    if i < 1 { return false }
    let (a, b, l) = (value[i], value[i - 1], level_fn(i - 1));
    !(a.is_nan() || b.is_nan() || l.is_nan()) && b <= l && a > l
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(c: f64) -> Bar {
        Bar { time: 0, open: c, high: c + 0.001, low: c - 0.001, close: c, volume: 100.0 }
    }

    #[test]
    fn macd_calentamiento_y_valores() {
        // serie plana: MACD y señal son 0 cuando existen; NaN antes
        let plana = vec![1.1000; 60];
        let (linea, senal, hist) = macd(&plana, 12, 26, 9);
        assert!(linea[24].is_nan() && !linea[25].is_nan(), "línea desde slow-1");
        assert!(senal[32].is_nan() && !senal[33].is_nan(), "señal desde slow+signal-2");
        assert!(linea[59].abs() < 1e-12 && senal[59].abs() < 1e-12 && hist[59].abs() < 1e-12);
        // serie creciente: la EMA rápida va sobre la lenta, MACD positivo
        let creciente: Vec<f64> = (0..60).map(|i| 1.1000 + i as f64 * 0.001).collect();
        let (linea, senal, _) = macd(&creciente, 12, 26, 9);
        assert!(linea[59] > 0.0 && senal[59] > 0.0, "MACD positivo en tendencia alcista");
        // datos insuficientes: todo NaN, sin pánico
        let (l, s, h) = macd(&[1.0, 2.0], 12, 26, 9);
        assert!(l.iter().all(|v| v.is_nan()) && s.iter().all(|v| v.is_nan())
            && h.iter().all(|v| v.is_nan()));
    }

    #[test]
    fn cci_calentamiento_y_valores() {
        // precio típico plano: desviación cero → NaN, no infinito
        let planas: Vec<Bar> = (0..30).map(|_| bar(1.1000)).collect();
        assert!(cci(&planas, 14).iter().all(|v| v.is_nan()));
        // salto al final: CCI muy positivo en la última vela
        let mut bars: Vec<Bar> = (0..29).map(|i| bar(1.1000 + (i % 3) as f64 * 0.0002)).collect();
        bars.push(bar(1.1100));
        let v = cci(&bars, 14);
        assert!(v[12].is_nan() && !v[13].is_nan(), "CCI desde period-1");
        assert!(v[29] > 100.0, "CCI {} tras el salto", v[29]);
        assert!(cci(&bars[..5], 14).iter().all(|x| x.is_nan()));
    }
}
