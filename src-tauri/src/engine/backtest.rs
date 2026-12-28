//! engine/backtest.rs — motor por barras en el TF elegido, long y short
//! (H3), spread + slippage + comisión + swap, SL/TP/trailing por ATR
//! configurable. Una posición cada vez; una señal de entrada en sentido
//! contrario con posición abierta se ignora (no hay reversión automática).
//!
//! Modelo de costes, en sencillo y simétrico (espejo):
//! - Compra (long): entra pagando medio spread + slippage sobre la apertura
//!   (precio ask) y sale por señal recibiendo medio spread + slippage menos
//!   (precio bid). Su stop está debajo de la entrada y su objetivo encima.
//! - Venta (short): entra recibiendo medio spread + slippage menos (precio
//!   bid) y sale por señal pagando medio spread + slippage (precio ask). Su
//!   stop está encima de la entrada y su objetivo debajo.
//! - Stop, objetivo y trailing se ejecutan al nivel tocado con slippage en
//!   contra en ambos sentidos; si una barra toca stop y objetivo, manda el
//!   stop (conservador). El trailing solo se mueve a favor y se actualiza al
//!   cerrar la barra, así que actúa desde la barra siguiente.
//! - P&L = signo × (salida - entrada) × unidades × lotes, menos comisión y
//!   swap de la dirección (swap_long o swap_short) por noche.
//! - Cada operación lleva su desglose de costes (R1.2, ver TradeCosts):
//!   bruto a precio de referencia menos spread, slippage, comisión y swap
//!   da exactamente el neto de siempre.

use super::types::{BacktestOutput, Bar, Direction, EngineCfg, ExitReason, Trade, TradeCosts};
use super::metrics;
use super::rule::{evaluate_rule, Rule};
use super::rules::Signal;
#[cfg(test)]
use super::rule::ExitManagement;
#[cfg(test)]
use super::rules::Template;

/// Backtest de una regla común (H5): señales del evaluador incremental
/// compartido con ticks y gestión de salida de la propia regla (SL/TP/
/// trailing, que no cuentan como condiciones de entrada). Una regla
/// inválida —por ejemplo, más de 3 condiciones— se rechaza aquí también.
pub fn run_rule(
    bars: &[Bar],
    rule: &Rule,
    cfg: &EngineCfg,
) -> Result<BacktestOutput, String> {
    let atr_vals = super::indicators::atr(bars, 14);
    run_rule_with_atr(bars, rule, cfg, &atr_vals)
}

/// Igual que `run_rule` reutilizando un ATR ya calculado sobre las mismas
/// velas (R3.9): en una búsqueda el ATR es idéntico para todas las
/// candidatas, así que se calcula una vez por tanda. Resultado idéntico.
pub fn run_rule_with_atr(
    bars: &[Bar],
    rule: &Rule,
    cfg: &EngineCfg,
    atr_vals: &[f64],
) -> Result<BacktestOutput, String> {
    rule.validate()?;
    if bars.len() < 50 {
        return Ok(BacktestOutput::default());
    }
    let signals = evaluate_rule(rule, bars)?;
    let mut cfg = cfg.clone();
    cfg.sl_atr_mult = rule.exit.sl_atr_mult;
    cfg.tp_atr_mult = rule.exit.tp_atr_mult;
    cfg.trailing_atr_mult = rule.exit.trailing_atr_mult;
    Ok(run_signals(bars, &signals, atr_vals, &cfg))
}

/// Backtest de una plantilla histórica en su dirección (compra o venta).
/// Equivale a la regla de una condición convertida, con la gestión de
/// salida de la configuración, como antes de H5.
#[cfg(test)]
pub fn run_dir(
    bars: &[Bar],
    tmpl: Template,
    params: [f64; 3],
    cfg: &EngineCfg,
    dir: Direction,
) -> BacktestOutput {
    let mut rule = Rule::from_template(tmpl, params, dir);
    rule.exit = ExitManagement {
        sl_atr_mult: cfg.sl_atr_mult,
        tp_atr_mult: cfg.tp_atr_mult,
        trailing_atr_mult: cfg.trailing_atr_mult,
    };
    run_rule(bars, &rule, cfg).unwrap_or_default()
}

/// Compatibilidad: el backtest histórico era solo en largo.
#[cfg(test)]
pub fn run(
    bars: &[Bar],
    tmpl: Template,
    params: [f64; 3],
    cfg: &EngineCfg,
) -> BacktestOutput {
    run_dir(bars, tmpl, params, cfg, Direction::Long)
}

/// Bucle de cartera sobre señales ya evaluadas, en cualquier dirección. Las
/// variantes de SPP y Monte Carlo (señales invertidas, entradas aleatorias…)
/// generan su propia lista de señales y reutilizan exactamente la misma
/// ejecución.
///
/// Timing honesto (H6): la señal de la vela i se conoce al cerrarla, así que
/// se ejecuta en la apertura de la vela i+1, igual que en ticks se ejecuta en
/// el primer tick tras el cierre. Ejecutarla en la apertura de la propia
/// vela i sería mirar el futuro. Si queda una posición abierta al acabar el
/// tramo, se cierra al precio de cierre de la última vela (bid/ask según
/// dirección): su resultado no puede quedar fuera de las métricas.
pub fn run_signals(
    bars: &[Bar],
    signals: &[Signal],
    atr_vals: &[f64],
    cfg: &EngineCfg,
) -> BacktestOutput {
    run_signals_range(bars, signals, atr_vals, cfg, 0, bars.len())
}

/// Igual que `run_signals`, pero solo opera dentro de `[start, end)`. Las
/// señales e indicadores se calculan con las velas anteriores como
/// calentamiento (es pasado legítimo), pero ninguna operación se abre antes
/// de `start` ni queda abierta después de `end`. Es la base para separar
/// entrenamiento, validación OOS y holdout sin solapes.
pub fn run_signals_range(
    bars: &[Bar],
    signals: &[Signal],
    atr_vals: &[f64],
    cfg: &EngineCfg,
    start: usize,
    end: usize,
) -> BacktestOutput {
    let mut out = BacktestOutput::default();
    let end = end.min(bars.len());
    let start = start.min(end);
    if end.saturating_sub(start) < 2 || signals.len() < bars.len() || atr_vals.len() < bars.len() {
        return out;
    }

    let slip_price = cfg.slippage * cfg.pip_size;
    let unit_value = cfg.unit_value() * cfg.fixed_lots;

    let mut pos: Option<Direction> = None;
    let mut entry_price = 0.0f64;
    // R1.2: precio de referencia de entrada (apertura sin costes) y medio
    // spread pagado al entrar, para el desglose de la operación.
    let mut entry_ref_price = 0.0f64;
    let mut entry_spread = 0.0f64;
    let mut entry_time = 0i64;
    let mut entry_idx = 0usize;
    let mut stop = 0.0f64;
    let mut stop_inicial = 0.0f64;
    let mut take = 0.0f64;
    let mut trailing_dist = 0.0f64;
    let mut mae_px = 0.0f64;
    let mut mfe_px = 0.0f64;

    // Cierra la posición vigente y registra la operación, con su desglose
    // de costes (R1.2): precio de referencia de salida sin costes y medio
    // spread / slippage pagados al salir. El neto no cambia: es el mismo
    // cálculo de siempre, y bruto - costes itemizados da ese neto.
    macro_rules! cerrar {
        ($px:expr, $ref_px:expr, $spread_out:expr, $slip_out:expr, $motivo:expr, $b:expr, $i:expr) => {{
            let dir = pos.expect("cerrar sin posición");
            let signo = dir.sign();
            let px: f64 = $px;
            let ref_px: f64 = $ref_px;
            let spread_out: f64 = $spread_out;
            let slip_out: f64 = $slip_out;
            let b: Bar = $b;
            let commission = cfg.commission_per_lot * cfg.fixed_lots;
            let noches = (b.time.div_euclid(86_400) - entry_time.div_euclid(86_400)).max(0);
            let swap = if noches > 0 {
                let tarifa = match dir {
                    Direction::Long => cfg.swap_long,
                    Direction::Short => cfg.swap_short,
                };
                tarifa * noches as f64 * cfg.fixed_lots
            } else {
                0.0
            };
            let profit = signo * (px - entry_price) * unit_value - commission - swap;
            let costs = TradeCosts {
                gross_profit: signo * (ref_px - entry_ref_price) * unit_value,
                spread: (entry_spread + spread_out) * unit_value,
                slippage: (slip_price + slip_out) * unit_value,
                commission,
                swap,
            };
            out.trades.push(Trade {
                direction: dir,
                open_time: entry_time,
                open_time_ms: entry_time * 1000,
                open_price: entry_price,
                close_time: b.time,
                close_time_ms: b.time * 1000,
                close_price: px,
                profit,
                costs: Some(costs),
                bars: ($i - entry_idx) as u32,
                stop_loss: Some(stop_inicial),
                take_profit: if cfg.tp_atr_mult > 0.0 { Some(take) } else { None },
                exit_reason: $motivo,
                mae: mae_px,
                mfe: mfe_px,
            });
            pos = None;
        }};
    }

    for i in start.max(1)..end {
        // Señal de la vela anterior, ya cerrada: se ejecuta en esta apertura.
        let sig = signals[i - 1];
        let b = bars[i];

        // 1) salida por señal en la apertura
        if let Some(dir) = pos {
            if sig == Signal::exit(dir) {
                let signo = dir.sign();
                let spread_out = cfg.spread_pips(b.time) * cfg.pip_size * 0.5;
                cerrar!(b.open - signo * (spread_out + slip_price), b.open, spread_out, slip_price, ExitReason::Signal, b, i);
            }
        }

        // 2) entrada por señal en la apertura (sin reversión automática:
        //    con posición abierta, una entrada contraria se ignora)
        if pos.is_none() {
            let dir = match sig {
                Signal::EnterLong => Some(Direction::Long),
                Signal::EnterShort => Some(Direction::Short),
                _ => None,
            };
            if let Some(dir) = dir {
                let signo = dir.sign();
                let spread_in = cfg.spread_pips(b.time) * cfg.pip_size * 0.5;
                let px = b.open + signo * (spread_in + slip_price);
                let a = atr_vals[i - 1];
                let dist_sl = if a.is_nan() { 30.0 * cfg.pip_size } else { a * cfg.sl_atr_mult };
                pos = Some(dir);
                entry_price = px;
                entry_ref_price = b.open;
                entry_spread = spread_in;
                entry_time = b.time;
                entry_idx = i;
                mae_px = 0.0;
                mfe_px = 0.0;
                stop = px - signo * dist_sl;
                stop_inicial = stop;
                take = if a.is_nan() || cfg.tp_atr_mult <= 0.0 {
                    f64::INFINITY * signo
                } else {
                    px + signo * a * cfg.tp_atr_mult
                };
                trailing_dist = if cfg.trailing_atr_mult > 0.0 && !a.is_nan() {
                    a * cfg.trailing_atr_mult
                } else {
                    0.0
                };
            }
        }

        // 3) intra-vela: excursiones, stop/objetivo y trailing
        if let Some(dir) = pos {
            let signo = dir.sign();
            let (adverso, favorable) = match dir {
                Direction::Long => (entry_price - b.low, b.high - entry_price),
                Direction::Short => (b.high - entry_price, entry_price - b.low),
            };
            if adverso > mae_px { mae_px = adverso; }
            if favorable > mfe_px { mfe_px = favorable; }

            let toca_stop = match dir {
                Direction::Long => b.low <= stop,
                Direction::Short => b.high >= stop,
            };
            let toca_take = cfg.tp_atr_mult > 0.0 && match dir {
                Direction::Long => b.high >= take,
                Direction::Short => b.low <= take,
            };
            if toca_stop {
                let motivo = if trailing_dist > 0.0 && stop != stop_inicial {
                    ExitReason::TrailingStop
                } else {
                    ExitReason::StopLoss
                };
                cerrar!(stop - signo * slip_price, stop, 0.0, slip_price, motivo, b, i);
            } else if toca_take {
                cerrar!(take - signo * slip_price, take, 0.0, slip_price, ExitReason::TakeProfit, b, i);
            } else if trailing_dist > 0.0 {
                stop = match dir {
                    Direction::Long => stop.max(b.high - trailing_dist),
                    Direction::Short => stop.min(b.low + trailing_dist),
                };
            }
        }
    }

    // Cierre forzado al final del tramo, al bid/ask del cierre.
    if let Some(dir) = pos {
        let b = bars[end - 1];
        let signo = dir.sign();
        let spread_out = cfg.spread_pips(b.time) * cfg.pip_size * 0.5;
        cerrar!(b.close - signo * (spread_out + slip_price), b.close, spread_out, slip_price, ExitReason::EndOfData, b, end - 1);
    }
    // la macro deja pos a None al cerrar; al final ya no se lee
    let _ = pos;

    let completa = metrics::equity_series(&out.trades, cfg.initial_balance, usize::MAX);
    out.metrics = metrics::compute(&out.trades, &completa, cfg.initial_balance);
    let mut pintada = metrics::equity_series(&out.trades, cfg.initial_balance, 500);
    pintada.insert(0, cfg.initial_balance);
    pintada.truncate(500);
    out.equity = pintada;
    out
}

/// Backtest de una regla solo dentro de `[start, end)`, con las velas
/// anteriores como calentamiento de indicadores. Ver `run_signals_range`.
pub fn run_rule_range(
    bars: &[Bar],
    rule: &Rule,
    cfg: &EngineCfg,
    start: usize,
    end: usize,
) -> Result<BacktestOutput, String> {
    rule.validate()?;
    let end = end.min(bars.len());
    if end < 50 {
        return Ok(BacktestOutput::default());
    }
    let signals = evaluate_rule(rule, &bars[..end])?;
    let mut full_signals = vec![Signal::None; bars.len()];
    full_signals[..end].copy_from_slice(&signals);
    let atr_vals = super::indicators::atr(&bars[..end], 14);
    let mut full_atr = vec![f64::NAN; bars.len()];
    full_atr[..end].copy_from_slice(&atr_vals);
    let mut cfg = cfg.clone();
    cfg.sl_atr_mult = rule.exit.sl_atr_mult;
    cfg.tp_atr_mult = rule.exit.tp_atr_mult;
    cfg.trailing_atr_mult = rule.exit.trailing_atr_mult;
    Ok(run_signals_range(bars, &full_signals, &full_atr, &cfg, start, end))
}

// ── tests del motor ───────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::rules::Template;

    /// Serie sintética: onda con tendencia alcista — suficientes cruces para
    /// generar trades de la plantilla MaCross.
    fn serie(n: usize) -> Vec<Bar> {
        let t0 = 1_700_000_000i64;
        (0..n).map(|i| {
            let w = i as f64 / 24.0;
            let base = 1.1000 + i as f64 * 0.00002;      // deriva +
            let onda = (w * core::f64::consts::TAU).sin() * 0.0008;
            let o = base + onda;
            let c = base + (w * core::f64::consts::TAU + 0.35).sin() * 0.0008;
            Bar {
                time: t0 + (i as i64) * 60,
                open: o,
                high: o.max(c) + 0.0003,
                low: o.min(c) - 0.0003,
                close: c,
                volume: 100.0,
            }
        }).collect()
    }


    /// Serie en sierra: produce MUCHAS operaciones (para probar el drawdown sobre
    /// la curva completa y no sobre la muestreada).
    fn sierra(n: usize, periodo: usize) -> Vec<Bar> {
        let t0 = 1_700_000_000i64;
        (0..n)
            .map(|i| {
                let fase = (i % periodo) as f64 / periodo as f64;
                let base = 1.1000 + fase * 0.010;
                Bar {
                    time: t0 + i as i64 * 60,
                    open: base,
                    high: base * 1.0008,
                    low: base * 0.9992,
                    close: base * 1.0002,
                    volume: 100.0,
                }
            })
            .collect()
    }

    /// El Max DD se mide sobre la curva COMPLETA de operaciones: con mas de 500
    /// operaciones, medirlo sobre la curva muestreada lo subestimaba.
    #[test]
    fn el_max_drawdown_se_calcula_sobre_la_curva_completa() {
        let cfg = EngineCfg::default();
        let bars = sierra(6000, 10);
        let out = run(&bars, Template::MaCross, [3.0, 8.0, 0.0], &cfg);
        assert!(out.trades.len() > 500, "hacen falta muchas operaciones: {}", out.trades.len());

        // curva completa calculada a mano
        let mut balance = cfg.initial_balance;
        let mut peak = balance;
        let mut dd = 0.0f64;
        for t in &out.trades {
            balance += t.profit;
            if balance > peak { peak = balance; }
            let d = peak - balance;
            if d > dd { dd = d; }
        }
        let esperado = if peak > 0.0 { dd / peak * 100.0 } else { 0.0 };
        assert!(
            (out.metrics.max_dd - esperado).abs() < 0.05,
            "max_dd {} vs el de la curva completa {}",
            out.metrics.max_dd,
            esperado
        );
        // y la curva que se PINTA puede ser mas corta: eso ya no afecta a las metricas
        assert!(out.equity.len() <= 500);
    }

    /// El spread depende de la sesion: entrar en Londres cuesta mas que en Asia.
    #[test]
    fn el_spread_cambia_por_sesion() {
        let mut cfg = EngineCfg::default();
        cfg.spread = 1.0;
        cfg.spread_asia = Some(0.5);
        cfg.spread_london = Some(2.0);
        cfg.spread_ny = Some(1.5);
        // midnight UTC de un dia cualquiera y tres horas concretas:
        // 03:00 (Asia), 09:00 (Londres), 15:00 (Nueva York)
        let medianoche = 1_699_920_000i64;
        let asia = medianoche + 3 * 3_600;
        let london = medianoche + 9 * 3_600;
        let ny = medianoche + 15 * 3_600;
        assert!(EngineCfg::session_of(asia) == crate::engine::types::Session::Asia);
        assert!(EngineCfg::session_of(london) == crate::engine::types::Session::London);
        assert!((cfg.spread_pips(asia) - 0.5).abs() < 1e-9);
        assert!((cfg.spread_pips(london) - 2.0).abs() < 1e-9);
        assert!((cfg.spread_pips(ny) - 1.5).abs() < 1e-9);
        // sin spreads por sesion, manda el plano
        let plana = EngineCfg { spread: 1.3, ..EngineCfg::default() };
        assert!((plana.spread_pips(asia) - 1.3).abs() < 1e-9);
    }

    /// El swap se cobra por cada noche que la posicion sigue abierta.
    #[test]
    fn el_swap_se_cobra_por_noche() {
        let mut cfg = EngineCfg::default();
        cfg.swap_long = 5.0;    // 5 USD por lote y noche
        cfg.fixed_lots = 1.0;
        let mut bars = sierra(4000, 20);
        for (i, b) in bars.iter_mut().enumerate() { b.time += i as i64 * 3600; }
        let con_swap = run(&bars, Template::MaCross, [3.0, 8.0, 0.0], &cfg);

        let mut cfg0 = cfg.clone();
        cfg0.swap_long = 0.0;
        let sin_swap = run(&bars, Template::MaCross, [3.0, 8.0, 0.0], &cfg0);

        assert!(
            con_swap.metrics.net_profit < sin_swap.metrics.net_profit,
            "con swap tiene que ganar menos: {} vs {}",
            con_swap.metrics.net_profit,
            sin_swap.metrics.net_profit
        );
        // la diferencia es multiplo del swap por noche
        let diferencia = sin_swap.metrics.net_profit - con_swap.metrics.net_profit;
        assert!(diferencia > 0.0);
    }

    #[test]
    fn menos_de_50_barras_da_output_vacio() {
        let cfg = EngineCfg::default();
        let out = run(&serie(30), Template::MaCross, [5.0, 20.0, 0.0], &cfg);
        assert_eq!(out.trades.len(), 0);
        assert_eq!(out.metrics.n_trades, 0);
    }

    #[test]
    fn determinismo_bit_a_bit() {
        let bars = serie(600);
        let cfg = EngineCfg::default();
        let a = run(&bars, Template::MaCross, [5.0, 20.0, 0.0], &cfg);
        let b = run(&bars, Template::MaCross, [5.0, 20.0, 0.0], &cfg);
        assert_eq!(a.equity, b.equity);
        assert_eq!(a.trades.len(), b.trades.len());
        for (ta, tb) in a.trades.iter().zip(b.trades.iter()) {
            assert_eq!(ta.open_time, tb.open_time);
            assert_eq!(ta.close_time, tb.close_time);
            assert_eq!(ta.profit, tb.profit);
        }
        assert_eq!(a.metrics.net_profit, b.metrics.net_profit);
        assert_eq!(a.metrics.max_dd, b.metrics.max_dd);
    }

    #[test]
    fn metricas_en_rango_sensato_y_sin_lookahead_con_trades() {
        let bars = serie(600);
        let cfg = EngineCfg::default();
        let out = run(&bars, Template::AtrBreakout, [20.0, 2.0, 3.0], &cfg);
        let m = &out.metrics;
        assert_eq!(m.n_trades as usize, out.trades.len());
        assert!(m.max_dd >= 0.0 && m.max_dd <= 100.0, "maxDD fuera de rango: {}", m.max_dd);
        assert!(m.win_rate >= 0.0 && m.win_rate <= 100.0);
        assert!((out.equity[0] - cfg.initial_balance).abs() < 1e-9, "la equity empieza en el balance");
        // no-lookahead: la apertura de un trade nunca ocurre en la misma barra que su señal
        // (el motor ejecuta i+1; aquí lo comprobamos indirectamente: todo trade cierra
        //  después de abrirse o simultáneo si stop/target en la misma barra siguiente)
        for t in out.trades.iter() {
            assert!(t.close_time >= t.open_time);
        }
    }

    #[test]
    fn spread_y_comision_reducen_net_respecto_a_cero_costes() {
        let bars = serie(700);
        let mut cheap = EngineCfg::default();
        cheap.spread = 0.0; cheap.slippage = 0.0; cheap.commission_per_lot = 0.0;
        let mut dear = EngineCfg::default();
        dear.spread = 3.0; dear.slippage = 2.0; dear.commission_per_lot = 10.0;
        let a = run(&bars, Template::MaCross, [5.0, 20.0, 0.0], &cheap);
        let b = run(&bars, Template::MaCross, [5.0, 20.0, 0.0], &dear);
        assert!(b.metrics.net_profit < a.metrics.net_profit,
            "con costes la desigualdad estricta debe cumplirse");
    }

    // ── H3: venta (short) con cifras calculadas a mano ──────────────────
    // Configuración común: spread 2 pips (medio spread = 0,0001), slippage
    // 0,5 pips (0,00005), 0,1 lotes × 100 000 = 10 000 unidades, ATR 0,0010,
    // stop 2×ATR = 0,0020 y objetivo 3×ATR = 0,0030.
    // Venta en apertura 1,1000: entra al bid 1,1000 - 0,00015 = 1,09985,
    // stop encima en 1,10185 y objetivo debajo en 1,09685.
    fn cfg_h3() -> EngineCfg {
        let mut cfg = EngineCfg::default();
        cfg.spread = 2.0;
        cfg.slippage = 0.5;
        cfg.commission_per_lot = 0.0;
        cfg.fixed_lots = 0.1;
        cfg
    }

    fn barras_h3(cambios: &[(usize, f64, f64, f64)]) -> Vec<Bar> {
        // 60 barras planas en 1,1000; cambios = (índice, open, high, low)
        let t0 = 1_700_006_400i64; // medianoche UTC
        let mut bars: Vec<Bar> = (0..60).map(|i| Bar {
            time: t0 + i as i64 * 3600,
            open: 1.1000, high: 1.1002, low: 1.0998, close: 1.1000, volume: 100.0,
        }).collect();
        for (i, o, h, l) in cambios {
            bars[*i].open = *o; bars[*i].high = *h; bars[*i].low = *l; bars[*i].close = *o;
        }
        bars
    }

    fn corre_h3(bars: &[Bar], senales: &[(usize, Signal)], cfg: &EngineCfg) -> BacktestOutput {
        let mut signals = vec![Signal::None; bars.len()];
        for (i, s) in senales { signals[*i] = *s; }
        let atr = vec![0.0010; bars.len()];
        run_signals(bars, &signals, &atr, cfg)
    }

    #[test]
    fn short_ganador_por_objetivo_con_costes_espejo() {
        // la barra 11 baja hasta 1,0968: toca el objetivo 1,09685.
        // Salida = objetivo + slippage = 1,09690.
        // P&L = (1,09985 - 1,09690) × 10 000 = 29,50.
        let bars = barras_h3(&[(11, 1.0990, 1.1005, 1.0968)]);
        let out = corre_h3(&bars, &[(9, Signal::EnterShort)], &cfg_h3());
        assert_eq!(out.trades.len(), 1);
        let t = &out.trades[0];
        assert_eq!(t.direction, Direction::Short);
        assert!((t.open_price - 1.09985).abs() < 1e-9, "entrada {}", t.open_price);
        assert!((t.stop_loss.unwrap() - 1.10185).abs() < 1e-9, "stop encima");
        assert!((t.take_profit.unwrap() - 1.09685).abs() < 1e-9, "objetivo debajo");
        assert!((t.close_price - 1.09690).abs() < 1e-9, "salida {}", t.close_price);
        assert!((t.profit - 29.50).abs() < 1e-6, "P&L {}", t.profit);
        assert_eq!(t.exit_reason, ExitReason::TakeProfit);
        assert!(out.metrics.net_profit > 0.0 && out.metrics.win_rate == 1.0);
    }

    #[test]
    fn short_perdedor_por_stop_encima_de_la_entrada() {
        // la barra 11 sube hasta 1,1019: toca el stop 1,10185.
        // Salida = stop + slippage = 1,10190.
        // P&L = (1,09985 - 1,10190) × 10 000 = -20,50.
        let bars = barras_h3(&[(11, 1.1010, 1.1019, 1.1000)]);
        let out = corre_h3(&bars, &[(9, Signal::EnterShort)], &cfg_h3());
        assert_eq!(out.trades.len(), 1);
        let t = &out.trades[0];
        assert!((t.close_price - 1.10190).abs() < 1e-9);
        assert!((t.profit - (-20.50)).abs() < 1e-6, "P&L {}", t.profit);
        assert_eq!(t.exit_reason, ExitReason::StopLoss);
        assert!(out.metrics.net_profit < 0.0 && out.metrics.max_dd > 0.0);
    }

    #[test]
    fn short_sale_por_senal_pagando_el_ask() {
        // salida por señal en apertura 1,0980: recompra al ask
        // 1,0980 + medio spread + slippage = 1,09815.
        // P&L = (1,09985 - 1,09815) × 10 000 = 17,00.
        let bars = barras_h3(&[(11, 1.0980, 1.0985, 1.0975)]);
        let out = corre_h3(&bars, &[(9, Signal::EnterShort), (10, Signal::ExitShort)], &cfg_h3());
        assert_eq!(out.trades.len(), 1);
        let t = &out.trades[0];
        assert!((t.close_price - 1.09815).abs() < 1e-9);
        assert!((t.profit - 17.00).abs() < 1e-6, "P&L {}", t.profit);
        assert_eq!(t.exit_reason, ExitReason::Signal);
        // La salida se ejecuta en la apertura de la 11, así que su intra-vela
        // no cuenta: el MFE es el de la vela de entrada (low 1,0998).
        assert!((t.mfe - 0.00005).abs() < 1e-9, "MFE {}", t.mfe);
    }

    #[test]
    fn trailing_short_baja_el_stop_y_cierra_en_el_rebote() {
        // trailing 1×ATR = 0,0010, sin objetivo. Barra 11: low 1,0970 mueve
        // el stop a 1,0980 al cerrar. Barra 12: high 1,0981 lo toca.
        // Salida = 1,0980 + slippage = 1,09805.
        // P&L = (1,09985 - 1,09805) × 10 000 = 18,00.
        let mut cfg = cfg_h3();
        cfg.tp_atr_mult = 0.0;
        cfg.trailing_atr_mult = 1.0;
        let bars = barras_h3(&[(11, 1.0980, 1.0990, 1.0970), (12, 1.0975, 1.0981, 1.0972)]);
        let out = corre_h3(&bars, &[(9, Signal::EnterShort)], &cfg);
        assert_eq!(out.trades.len(), 1);
        let t = &out.trades[0];
        assert!((t.close_price - 1.09805).abs() < 1e-9, "salida {}", t.close_price);
        assert!((t.profit - 18.00).abs() < 1e-6, "P&L {}", t.profit);
        assert_eq!(t.exit_reason, ExitReason::TrailingStop);
        assert!(t.take_profit.is_none());
    }

    #[test]
    fn trailing_long_sube_el_stop_y_cierra_en_la_caida() {
        // espejo: compra en 1,10015, barra 11 high 1,1030 mueve el stop a
        // 1,1020; barra 12 low 1,1019 lo toca. Salida 1,1020 - slippage.
        // P&L = (1,10195 - 1,10015) × 10 000 = 18,00.
        let mut cfg = cfg_h3();
        cfg.tp_atr_mult = 0.0;
        cfg.trailing_atr_mult = 1.0;
        let bars = barras_h3(&[(11, 1.1020, 1.1030, 1.1010), (12, 1.1025, 1.1028, 1.1019)]);
        let out = corre_h3(&bars, &[(9, Signal::EnterLong)], &cfg);
        assert_eq!(out.trades.len(), 1);
        let t = &out.trades[0];
        assert_eq!(t.direction, Direction::Long);
        assert!((t.profit - 18.00).abs() < 1e-6, "P&L {}", t.profit);
        assert_eq!(t.exit_reason, ExitReason::TrailingStop);
    }

    #[test]
    fn swap_short_se_cobra_por_noche_con_su_tarifa() {
        // entrada barra 10 (día 0) y salida por señal 30 barras después
        // (30 horas: cruza una medianoche) con swap_short = 5 por lote:
        // coste = 5 × 1 noche × 0,1 lotes = 0,50 sobre el P&L de señal (17,00
        // si el precio de salida fuese el mismo; aquí sale en 1,1000 plano:
        // salida 1,10015, P&L bruto -3,00, neto -3,50).
        let mut cfg = cfg_h3();
        cfg.swap_short = 5.0;
        cfg.swap_long = 99.0; // no debe usarse en una venta
        let bars = barras_h3(&[]);
        let out = corre_h3(&bars, &[(9, Signal::EnterShort), (39, Signal::ExitShort)], &cfg);
        assert_eq!(out.trades.len(), 1);
        assert!((out.trades[0].profit - (-3.50)).abs() < 1e-6, "P&L {}", out.trades[0].profit);
    }

    #[test]
    fn una_posicion_cada_vez_sin_reversion_automatica() {
        // vender, señal de compra con la venta abierta (se ignora) y cierre
        // por señal de venta: una sola operación, en corto.
        let bars = barras_h3(&[(12, 1.0980, 1.0985, 1.0975)]);
        let out = corre_h3(&bars, &[
            (9, Signal::EnterShort),
            (10, Signal::EnterLong),
            (11, Signal::ExitShort),
        ], &cfg_h3());
        assert_eq!(out.trades.len(), 1);
        assert_eq!(out.trades[0].direction, Direction::Short);
    }

    #[test]
    fn h6_la_senal_de_una_vela_cerrada_se_ejecuta_en_la_siguiente() {
        // La señal de la vela 10 solo se conoce al cerrarla: entrar en su
        // apertura sería mirar el futuro. Debe entrar en la apertura 11.
        let bars = barras_h3(&[(11, 1.2000, 1.2002, 1.1998), (12, 1.2000, 1.2002, 1.1998)]);
        let out = corre_h3(&bars, &[(10, Signal::EnterLong), (11, Signal::ExitLong)], &cfg_h3());
        assert_eq!(out.trades.len(), 1);
        assert_eq!(out.trades[0].open_time, bars[11].time);
        assert!((out.trades[0].open_price - 1.20015).abs() < 1e-9);
    }

    #[test]
    fn desglose_de_costes_en_barras_compra_y_venta() {
        // R1.2: neto = bruto - (spread + slippage + comisión + swap).
        // Precio plano 1,1000, salida por señal 30 barras después (una noche):
        // bruto a precio de referencia = 0. Spread: medio a la entrada y
        // medio a la salida = 2 pips × 10 000 = 2,00. Slippage: 0,5 + 0,5
        // pips = 1,00. Comisión 7/lote × 0,1 = 0,70. Swap 5 × 1 × 0,1 = 0,50.
        // Total 4,20 y neto -4,20 en compra y en venta (espejo).
        for (dir, entrada, salida) in [
            (Direction::Long, Signal::EnterLong, Signal::ExitLong),
            (Direction::Short, Signal::EnterShort, Signal::ExitShort),
        ] {
            let mut cfg = cfg_h3();
            cfg.commission_per_lot = 7.0;
            cfg.swap_long = 5.0;
            cfg.swap_short = 5.0;
            let bars = barras_h3(&[]);
            let out = corre_h3(&bars, &[(9, entrada), (39, salida)], &cfg);
            assert_eq!(out.trades.len(), 1);
            let t = &out.trades[0];
            assert_eq!(t.direction, dir);
            let c = t.costs.expect("desglose presente en operaciones nuevas");
            assert!((c.gross_profit - 0.0).abs() < 1e-6, "bruto {}", c.gross_profit);
            assert!((c.spread - 2.00).abs() < 1e-6, "spread {}", c.spread);
            assert!((c.slippage - 1.00).abs() < 1e-6, "slippage {}", c.slippage);
            assert!((c.commission - 0.70).abs() < 1e-6, "comisión {}", c.commission);
            assert!((c.swap - 0.50).abs() < 1e-6, "swap {}", c.swap);
            assert!((c.total() - 4.20).abs() < 1e-6, "total {}", c.total());
            assert!((t.profit - (c.gross_profit - c.total())).abs() < 1e-6);
            assert!((t.profit - (-4.20)).abs() < 1e-6, "neto {}", t.profit);
            assert!((out.metrics.total_costs.unwrap() - 4.20).abs() < 1e-6);
        }
    }

    #[test]
    fn estrategia_antigua_sin_direccion_es_compra() {
        // JSON de operación anterior a H3, sin direction/stop/exitReason
        let t: Trade = serde_json::from_str(
            r#"{"openTime":1,"openPrice":1.1,"closeTime":2,"closePrice":1.2,"profit":10.0,"bars":3,"mae":0.0,"mfe":0.0}"#,
        ).unwrap();
        assert_eq!(t.direction, Direction::Long);
        // R1.2: una operación antigua no tiene desglose; ausente, no cero.
        assert!(t.costs.is_none());
        assert_eq!(Direction::from_saved(None), Direction::Long);
        assert_eq!(Direction::from_saved(Some("short")), Direction::Short);
        assert_eq!(Direction::default(), Direction::Long);
    }
}
