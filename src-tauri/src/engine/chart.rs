//! engine/chart.rs — datos del gráfico de operaciones de la ficha.
//!
//! Velas reales del dataset agregadas a un máximo de cubos para pintar sin
//! tirones (OHLC del cubo, no muestreo), indicadores de precio de la propia
//! regla, patrones en la vela de señal y explicación por operación con los
//! valores de cada condición en la vela cerrada que dio la señal (la
//! anterior a la entrada, como ejecuta el backtest en barras).

use super::indicators;
use super::rule::{Condition, Rule};
use super::types::{Bar, Direction, ExitReason, Trade};
use serde_json::{json, Value};

pub const MAX_CUBOS: usize = 600;

fn precio(v: f64) -> String {
    if v.abs() < 10.0 { format!("{v:.5}") } else { format!("{v:.2}") }
}
fn num(v: f64, dec: usize) -> String {
    format!("{v:.dec$}").replace('.', ",")
}
fn opt(v: Option<f64>) -> Value {
    match v {
        Some(x) if x.is_finite() => json!((x * 100_000.0).round() / 100_000.0),
        _ => Value::Null,
    }
}

/// Series de precio de la regla (medias y niveles de ruptura), alineadas
/// con las barras completas. Los indicadores de panel (RSI, MACD, CCI,
/// ATR) no se dibujan sobre el precio: van en la explicación con su valor.
fn overlays_regla(rule: &Rule, bars: &[Bar]) -> Vec<(String, String, Vec<f64>)> {
    let closes: Vec<f64> = bars.iter().map(|b| b.close).collect();
    let mut out = Vec::new();
    for cond in &rule.conditions {
        match cond {
            Condition::MaCross { fast, slow } => {
                out.push((format!("ema{fast}"), format!("EMA {fast}"),
                    indicators::ema(&closes, *fast as usize)));
                out.push((format!("sma{slow}"), format!("SMA {slow}"),
                    indicators::sma(&closes, *slow as usize)));
            }
            Condition::PriceVsEma { period } => {
                out.push((format!("ema{period}"), format!("EMA {period}"),
                    indicators::ema(&closes, *period as usize)));
            }
            Condition::PriceVsSma { period } => {
                out.push((format!("sma{period}"), format!("SMA {period}"),
                    indicators::sma(&closes, *period as usize)));
            }
            Condition::Breakout { lookback } => {
                let lb = *lookback as usize;
                let mut hh = vec![f64::NAN; bars.len()];
                let mut ll = vec![f64::NAN; bars.len()];
                for i in lb..bars.len() {
                    let ventana = &closes[i - lb..i];
                    hh[i] = ventana.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    ll[i] = ventana.iter().copied().fold(f64::INFINITY, f64::min);
                }
                out.push(("ruptura_max".into(), format!("Máximo {lookback} velas"), hh));
                out.push(("ruptura_min".into(), format!("Mínimo {lookback} velas"), ll));
            }
            _ => {}
        }
    }
    out
}

/// Explicación de una condición en la vela de señal `i`, con los mismos
/// valores que usa el evaluador incremental de la regla.
fn explicar_condicion(
    cond: &Condition, dir: Direction, bars: &[Bar], i: usize,
) -> Value {
    let closes: Vec<f64> = bars.iter().map(|b| b.close).collect();
    let c = bars[i].close;
    let larga = dir == Direction::Long;
    let (detalle, activa, disparo) = match cond {
        Condition::MaCross { fast, slow } => {
            let f = indicators::ema(&closes, *fast as usize);
            let s = indicators::sma(&closes, *slow as usize);
            let (fv, sv) = (f[i], s[i]);
            let activa = if larga { fv > sv } else { fv < sv };
            let disparo = i > 0 && if larga {
                f[i - 1] <= s[i - 1] && fv > sv
            } else {
                f[i - 1] >= s[i - 1] && fv < sv
            };
            (format!("EMA {fast} {} {} SMA {slow} {}",
                precio(fv), if fv > sv { "por encima de la" } else { "por debajo de la" },
                precio(sv)), activa, disparo)
        }
        Condition::PriceVsEma { period } => {
            let m = indicators::ema(&closes, *period as usize);
            let activa = if larga { c > m[i] } else { c < m[i] };
            let disparo = i > 0 && if larga {
                closes[i - 1] <= m[i - 1] && c > m[i]
            } else {
                closes[i - 1] >= m[i - 1] && c < m[i]
            };
            (format!("precio {} {} EMA {period} {}",
                precio(c), if c > m[i] { "por encima de la" } else { "por debajo de la" },
                precio(m[i])), activa, disparo)
        }
        Condition::PriceVsSma { period } => {
            let m = indicators::sma(&closes, *period as usize);
            let activa = if larga { c > m[i] } else { c < m[i] };
            let disparo = i > 0 && if larga {
                closes[i - 1] <= m[i - 1] && c > m[i]
            } else {
                closes[i - 1] >= m[i - 1] && c < m[i]
            };
            (format!("precio {} {} SMA {period} {}",
                precio(c), if c > m[i] { "por encima de la" } else { "por debajo de la" },
                precio(m[i])), activa, disparo)
        }
        Condition::RsiReversion { period, low, high } => {
            let r = indicators::rsi(&closes, *period as usize);
            let v = r[i];
            let activa = if larga { v < *low } else { v > *high };
            let disparo = i > 0 && if larga {
                r[i - 1] >= *low && v < *low
            } else {
                r[i - 1] <= *high && v > *high
            };
            (format!("RSI {period} en {}, {} del nivel {}",
                num(v, 1),
                if larga { "por debajo" } else { "por encima" },
                num(if larga { *low } else { *high }, 0)), activa, disparo)
        }
        Condition::MacdCross { fast, slow, signal } => {
            let (linea, senal, _) = indicators::macd(
                &closes, *fast as usize, *slow as usize, *signal as usize);
            let activa = if larga { linea[i] > senal[i] } else { linea[i] < senal[i] };
            let disparo = i > 0 && if larga {
                linea[i - 1] <= senal[i - 1] && linea[i] > senal[i]
            } else {
                linea[i - 1] >= senal[i - 1] && linea[i] < senal[i]
            };
            (format!("MACD {} {} su señal {}",
                num(linea[i], 5),
                if linea[i] > senal[i] { "por encima de" } else { "por debajo de" },
                num(senal[i], 5)), activa, disparo)
        }
        Condition::CciReversion { period, low, high } => {
            let v = indicators::cci(bars, *period as usize)[i];
            let activa = if larga { v > *low } else { v < *high };
            let prev = if i > 0 { indicators::cci(bars, *period as usize)[i - 1] } else { f64::NAN };
            let disparo = if larga { prev <= *low && v > *low } else { prev >= *high && v < *high };
            (format!("CCI {period} en {}, {} del nivel {}",
                num(v, 1),
                if larga { "por encima" } else { "por debajo" },
                num(if larga { *low } else { *high }, 0)), activa, disparo)
        }
        Condition::Breakout { lookback } => {
            let lb = *lookback as usize;
            if i >= lb {
                let ventana = &closes[i - lb..i];
                let hh = ventana.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let ll = ventana.iter().copied().fold(f64::INFINITY, f64::min);
                let activa = if larga { c >= ll } else { c <= hh };
                let disparo = if larga { c > hh } else { c < ll };
                (format!("cierre {} {} el extremo de las {lookback} velas anteriores ({})",
                    precio(c),
                    if disparo { "rompe" } else { "dentro de" },
                    precio(if larga { hh } else { ll })), activa, disparo)
            } else {
                ("sin velas suficientes para la ventana".into(), false, false)
            }
        }
        Condition::AtrVolatility { period, lookback } => {
            let atr = indicators::atr(bars, *period as usize);
            // media solo sobre ATR válidos (los primeros son NaN y una SMA
            // normal los propagaría), como hace el evaluador incremental
            let media_en = |j: usize| -> f64 {
                let validos: Vec<f64> = atr[..=j].iter().copied()
                    .filter(|v| v.is_finite()).collect();
                if validos.len() < *lookback as usize { return f64::NAN; }
                let ventana = &validos[validos.len() - *lookback as usize..];
                ventana.iter().sum::<f64>() / ventana.len() as f64
            };
            let media = media_en(i);
            let activa = atr[i].is_finite() && media.is_finite() && atr[i] > media;
            let disparo = i > 0 && atr[i - 1] <= media_en(i - 1) && activa;
            (format!("ATR {period} {} por encima de su media de {lookback} ({})",
                num(atr[i], 5), num(media, 5)), activa, disparo)
        }
        Condition::Pattern { pattern } => {
            let desde = i.saturating_sub(2);
            let detectado = pattern.detect(&bars[desde..=i]);
            (format!("{} en la vela de señal: {}",
                pattern.label_es(), pattern.description_es()), detectado, detectado)
        }
    };
    json!({
        "label": cond.label_es(),
        "detail": detalle,
        "active": activa,
        "trigger": disparo,
    })
}

fn motivo_salida(r: ExitReason) -> &'static str {
    match r {
        ExitReason::Signal => "señal contraria de la regla",
        ExitReason::StopLoss => "stop loss",
        ExitReason::TakeProfit => "objetivo alcanzado",
        ExitReason::TrailingStop => "trailing stop",
        ExitReason::EndOfData => "fin de los datos (posición cerrada al final)",
    }
}

/// Construye el JSON del gráfico: velas agregadas, overlays de la regla,
/// operaciones con explicación y corte fuera de entrenamiento.
pub fn build_chart(bars: &[Bar], rule: &Rule, trades: &[Trade], oos_from: f64) -> Value {
    if bars.is_empty() {
        return json!({ "candles": [], "trades": [], "overlays": [],
            "oosFrom": oos_from, "nBars": 0, "bucketBars": 1 });
    }
    let bucket = bars.len().div_ceil(MAX_CUBOS).max(1);
    let mut candles = Vec::new();
    let mut idx = 0;
    while idx < bars.len() {
        let fin = (idx + bucket).min(bars.len());
        let trozo = &bars[idx..fin];
        candles.push(json!({
            "t": trozo[0].time,
            "tEnd": trozo[trozo.len() - 1].time,
            "o": trozo[0].open,
            "h": trozo.iter().map(|b| b.high).fold(f64::NEG_INFINITY, f64::max),
            "l": trozo.iter().map(|b| b.low).fold(f64::INFINITY, f64::min),
            "c": trozo[trozo.len() - 1].close,
        }));
        idx = fin;
    }
    let n_cubos = candles.len();
    let cubo_de = |i: usize| (i / bucket).min(n_cubos - 1);
    let indice_de = |time: i64| -> Option<usize> {
        bars.binary_search_by_key(&time, |b| b.time).ok()
    };

    let overlays: Vec<Value> = overlays_regla(rule, bars).into_iter().map(|(key, label, serie)| {
        let puntos: Vec<Value> = (0..n_cubos).map(|cubo| {
            let ultimo = ((cubo + 1) * bucket - 1).min(bars.len() - 1);
            opt(Some(serie[ultimo]))
        }).collect();
        json!({ "key": key, "label": label, "points": puntos })
    }).collect();

    let atr14 = indicators::atr(bars, 14);
    let trades_json: Vec<Value> = trades.iter().enumerate().map(|(n, t)| {
        let entry_i = indice_de(t.open_time);
        let exit_i = indice_de(t.close_time).unwrap_or(bars.len() - 1);
        let signal_i = entry_i.and_then(|i| i.checked_sub(1));
        let explicacion: Vec<Value> = match signal_i {
            Some(si) => rule.conditions.iter()
                .map(|cond| explicar_condicion(cond, t.direction, bars, si)).collect(),
            None => Vec::new(),
        };
        let patrones: Vec<Value> = match signal_i {
            Some(si) => rule.conditions.iter().filter_map(|cond| match cond {
                Condition::Pattern { pattern }
                    if pattern.detect(&bars[si.saturating_sub(2)..=si]) =>
                    Some(json!({ "name": pattern.label_es(), "idx": cubo_de(si) })),
                _ => None,
            }).collect(),
            None => Vec::new(),
        };
        json!({
            "id": n,
            // compatibilidad con el gráfico anterior: idx = cubo de entrada
            "idx": entry_i.map(cubo_de).unwrap_or(0),
            "entryIdx": entry_i.map(cubo_de).unwrap_or(0),
            "exitIdx": cubo_de(exit_i),
            "signalIdx": signal_i.map(cubo_de),
            "dir": if t.direction == Direction::Short { "sell" } else { "buy" },
            "entry": t.open_price,
            "exit": t.close_price,
            "openTime": t.open_time,
            "closeTime": t.close_time,
            "signalTime": signal_i.map(|si| bars[si].time),
            "profit": (t.profit * 100.0).round() / 100.0,
            "stopLoss": opt(t.stop_loss),
            "takeProfit": opt(t.take_profit),
            "exitReason": motivo_salida(t.exit_reason),
            "atr": signal_i.map(|si| opt(Some(atr14[si]))).unwrap_or(Value::Null),
            "exitManagement": {
                "slAtrMult": rule.exit.sl_atr_mult,
                "tpAtrMult": rule.exit.tp_atr_mult,
                "trailingAtrMult": rule.exit.trailing_atr_mult,
            },
            "patterns": patrones,
            "explanation": explicacion,
            "explanationNote": if signal_i.is_none() {
                Some("No se ha podido localizar la vela de señal en este dataset; no se inventa la explicación.")
            } else { None },
        })
    }).collect();

    json!({
        "candles": candles,
        "trades": trades_json,
        "overlays": overlays,
        "oosFrom": oos_from,
        "oosLabel": format!("Validación + holdout (último {:.0} %: no se usó para elegir parámetros)", oos_from * 100.0),
        "nBars": bars.len(),
        "bucketBars": bucket,
        "dateFrom": bars.first().map(|b| b.time),
        "dateTo": bars.last().map(|b| b.time),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::backtest;
    use crate::engine::rule::{ExitManagement, Pattern};
    use crate::engine::types::EngineCfg;

    fn barras_tendencia(n: usize) -> Vec<Bar> {
        (0..n).map(|i| {
            let c = 1.1000 + i as f64 * 0.0004 + ((i % 7) as f64 - 3.0) * 0.0002;
            Bar { time: 1_700_000_000 + i as i64 * 3600,
                open: c - 0.0001, high: c + 0.0003, low: c - 0.0003,
                close: c, volume: 100.0 }
        }).collect()
    }

    #[test]
    fn velas_agregadas_e_indicador_de_la_regla() {
        let bars = barras_tendencia(5000);
        let rule = Rule { direction: Direction::Long,
            conditions: vec![Condition::PriceVsSma { period: 45 }],
            exit: ExitManagement::default() };
        let v = build_chart(&bars, &rule, &[], 0.5);
        let candles = v["candles"].as_array().unwrap();
        assert!(candles.len() <= MAX_CUBOS, "cubos {}", candles.len());
        assert_eq!(v["nBars"], 5000);
        // OHLC del primer cubo = agregado real, no muestreo
        let bucket = v["bucketBars"].as_u64().unwrap() as usize;
        assert_eq!(candles[0]["o"].as_f64().unwrap(), bars[0].open);
        assert_eq!(candles[0]["c"].as_f64().unwrap(), bars[bucket - 1].close);
        let overlays = v["overlays"].as_array().unwrap();
        assert_eq!(overlays.len(), 1);
        assert_eq!(overlays[0]["label"], "SMA 45");
    }

    #[test]
    fn operaciones_y_explicacion_cuadran_con_el_backtest() {
        let bars = barras_tendencia(400);
        let rule = Rule { direction: Direction::Long,
            conditions: vec![
                Condition::PriceVsSma { period: 20 },
                Condition::Pattern { pattern: Pattern::Doji },
            ],
            exit: ExitManagement::default() };
        let cfg = EngineCfg::default();
        let out = backtest::run_rule(&bars, &rule, &cfg).unwrap();
        let v = build_chart(&bars, &rule, &out.trades, 0.5);
        let trades = v["trades"].as_array().unwrap();
        assert_eq!(trades.len(), out.trades.len());
        for (tj, t) in trades.iter().zip(out.trades.iter()) {
            assert_eq!(tj["openTime"].as_i64().unwrap(), t.open_time);
            assert!((tj["profit"].as_f64().unwrap() - t.profit).abs() < 0.01);
            let expl = tj["explanation"].as_array().unwrap();
            assert_eq!(expl.len(), 2);
            assert!(expl[0]["detail"].as_str().unwrap().contains("SMA 20"));
            assert!(expl.iter().all(|e| e["active"].as_bool().unwrap()),
                "todas las condiciones activas en la vela de señal: {expl:?}");
            assert!(expl.iter().any(|e| e["trigger"].as_bool().unwrap()),
                "alguna condición dio la señal: {expl:?}");
        }
    }

    #[test]
    fn explicacion_atr_sin_nan() {
        // la media del ATR se calcula solo sobre valores válidos: los NaN
        // iniciales no deben propagarse al detalle mostrado
        let bars = barras_tendencia(400);
        let cond = Condition::AtrVolatility { period: 14, lookback: 50 };
        let e = explicar_condicion(&cond, Direction::Long, &bars, 200);
        let detalle = e["detail"].as_str().unwrap();
        assert!(!detalle.contains("NaN"), "detalle con NaN: {detalle}");
    }
}
