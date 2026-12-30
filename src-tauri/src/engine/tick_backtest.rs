//! engine/tick_backtest.rs — backtest sobre ticks reales (H4, R2.3).
//!
//! En sencillo: la estrategia se prueba viendo el precio tick a tick, como
//! lo ve MT5, en vez de solo velas. Las señales se calculan con velas
//! cerradas (la misma lógica de plantillas que el backtest en barras) y la
//! ejecución ocurre en ticks con bid/ask reales.
//!
//! Modelo de ejecución, y en qué se diferencia del de barras:
//! - Señal: al cerrar una vela del timeframe de la estrategia se evalúa la
//!   plantilla con esa vela ya cerrada y la señal se ejecuta en el primer
//!   tick posterior al cierre (el tick que abre la vela siguiente, como el
//!   OnTick de un EA de MT5). En barras, desde H6, la señal de la vela
//!   cerrada también se ejecuta en la apertura de la siguiente.
//! - Compra entra al ask de ese tick y sale por señal al bid; venta entra
//!   al bid y sale por señal al ask. El spread ya está dentro del bid/ask
//!   real, así que NO se suma el spread modelado de barras (sería cobrarlo
//!   dos veces). El slippage configurable sí se aplica, en contra, solo en
//!   ejecuciones a mercado (entrada y salida por señal).
//! - Stop, objetivo y trailing se disparan en el primer tick que los toca
//!   y se ejecutan al precio de ese tick (bid al cerrar una compra, ask al
//!   cerrar una venta), no al nivel teórico: si hay un hueco (gap), la
//!   salida es tras el hueco, como en MT5. En barras se ejecuta al nivel
//!   con slippage, porque la vela no dice por dónde pasó el precio.
//! - El trailing se actualiza tick a tick solo a favor (bid en compra, ask
//!   en venta), en vez de al cerrar la vela como en barras.
//! - Comisión por lote y swap por noche (swap_short en ventas) igual que
//!   en barras. Una posición cada vez, sin reversión automática.
//! - Cada operación lleva su desglose de costes (R1.2, ver TradeCosts):
//!   bruto a precio medio de los ticks de entrada y salida, menos el
//!   spread real, el slippage, la comisión y el swap, da el neto.
//! - Si al acabar los ticks queda una posición abierta, no se fuerza su
//!   cierre: queda fuera de las operaciones y se informa aparte.
//!
//! Todo es en streaming: los ticks llegan por iterador/callback (desde el
//! .sqt o el parser MT5) y nunca se cargan años de ticks en memoria. Las
//! velas cerradas solo se guardan si se pide (`collect_bars`), para la
//! comparación barras vs ticks; son muchas menos que los ticks.
//!
//! La hora es la del servidor tal cual viene en los ticks, sin convertir
//! zona horaria (decisión D10 pendiente), igual que en el importador.

use serde::Serialize;

use super::backtest;
use super::metrics;
use super::rule::{Rule, RuleEvaluator};
#[cfg(test)]
use super::rule::ExitManagement;
#[cfg(test)]
use super::rule::{evaluate_rule, Condition};
use super::rules::Signal;
#[cfg(test)]
use super::rules::Template;
use super::ticks::{Tick, TickBarAggregator};
use super::types::{BacktestOutput, Bar, Direction, EngineCfg, ExitReason, Trade, TradeCosts};

/// Posición que sigue abierta al acabar los ticks (no cuenta como operación).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PosicionAbierta {
    pub direction: Direction,
    pub open_time_ms: i64,
    pub open_price: f64,
    pub stop_loss: f64,
    pub take_profit: Option<f64>,
}

/// Resultado de una corrida sobre ticks: las mismas métricas y operaciones
/// que el backtest en barras, más el contexto de la corrida.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TickBacktestOutput {
    pub output: BacktestOutput,
    pub n_ticks: i64,
    pub n_bars: i64,
    /// Primer y último tick vistos, hora servidor en ms (0 si no hubo ticks).
    pub date_from_ms: i64,
    pub date_to_ms: i64,
    pub posicion_abierta: Option<PosicionAbierta>,
    /// Velas previas usadas solo para calentar indicadores (sin operar),
    /// como el historial que MT5 ya tiene antes del periodo del Tester.
    pub warmup_bars: usize,
    pub warmup_from_ms: i64,
    pub warmup_to_ms: i64,
    /// Velas cerradas agregadas desde los ticks (solo si se pidieron, para
    /// la comparación con barras). No se serializan: pueden ser muchas.
    #[serde(skip)]
    pub bars: Vec<Bar>,
}

// Las señales salen del evaluador incremental de la regla común
// (engine/rule.rs), el mismo que usa el backtest en barras: una sola
// definición de cada condición, sin desincronización posible entre vías.

// ── Motor tick ────────────────────────────────────────────────────────

struct Position {
    dir: Direction,
    entry_price: f64,
    // R1.2: precio medio del tick de entrada y medio spread / slippage
    // pagados al entrar, para el desglose de costes de la operación.
    entry_mid: f64,
    entry_spread: f64,
    entry_slip: f64,
    entry_time_ms: i64,
    stop: f64,
    stop_inicial: f64,
    take: Option<f64>,
    trailing_dist: f64,
    mae_px: f64,
    mfe_px: f64,
    entry_bar: i64,
}

/// Backtest sobre ticks en streaming. Se alimenta tick a tick con
/// `push_tick` y se recoge el resultado con `finish`.
pub struct TickBacktester {
    cfg: EngineCfg,
    aggregator: TickBarAggregator,
    signals: Option<RuleEvaluator>,
    collect_bars: bool,
    bars: Vec<Bar>,
    pending: Option<(Signal, f64)>, // señal de vela cerrada + ATR vigente
    pos: Option<Position>,
    trades: Vec<Trade>,
    n_ticks: i64,
    n_bars: i64,
    date_from_ms: i64,
    date_to_ms: i64,
    warmup_bars: usize,
    warmup_from_ms: i64,
    warmup_to_ms: i64,
    /// Señal de la última vela de calentamiento: en MT5 el primer tick del
    /// Tester evalúa la última vela cerrada anterior al periodo, así que
    /// esa señal puede ejecutarse en el primer tick si el calentamiento
    /// llega hasta justo antes de los ticks (hueco de fin de semana o
    /// festivo, no un dataset que termina meses antes).
    warmup_pending: Option<(Signal, f64, i64)>,
}

impl TickBacktester {
    /// Corrida de una estrategia: señales de su regla común (H5). La
    /// gestión de salida de la regla manda sobre la configuración.
    pub fn new_rule(
        timeframe: &str,
        rule: &Rule,
        cfg: &EngineCfg,
    ) -> Result<Self, String> {
        let mut cfg = cfg.clone();
        cfg.sl_atr_mult = rule.exit.sl_atr_mult;
        cfg.tp_atr_mult = rule.exit.tp_atr_mult;
        cfg.trailing_atr_mult = rule.exit.trailing_atr_mult;
        Ok(Self {
            cfg,
            aggregator: TickBarAggregator::new(timeframe)?,
            signals: Some(RuleEvaluator::new(rule.clone())?),
            collect_bars: false,
            bars: Vec::new(),
            pending: None,
            pos: None,
            trades: Vec::new(),
            n_ticks: 0,
            n_bars: 0,
            date_from_ms: 0,
            date_to_ms: 0,
            warmup_bars: 0,
            warmup_from_ms: 0,
            warmup_to_ms: 0,
            warmup_pending: None,
        })
    }

    /// Corrida de una plantilla histórica: equivale a su regla de una
    /// condición con la gestión de salida de la configuración.
    #[cfg(test)]
    pub fn new(
        timeframe: &str,
        tmpl: Template,
        params: [f64; 3],
        cfg: &EngineCfg,
        dir: Direction,
    ) -> Result<Self, String> {
        let mut rule = Rule::from_template(tmpl, params, dir);
        rule.exit = ExitManagement {
            sl_atr_mult: cfg.sl_atr_mult,
            tp_atr_mult: cfg.tp_atr_mult,
            trailing_atr_mult: cfg.trailing_atr_mult,
        };
        Self::new_rule(timeframe, &rule, cfg)
    }

    /// Corrida con señales inyectadas a mano (`queue_signal`): para tests
    /// con cifras calculadas y escenarios concretos.
    #[cfg(test)]
    pub fn new_manual(timeframe: &str, cfg: &EngineCfg) -> Result<Self, String> {
        Ok(Self {
            cfg: cfg.clone(),
            aggregator: TickBarAggregator::new(timeframe)?,
            signals: None,
            collect_bars: false,
            bars: Vec::new(),
            pending: None,
            pos: None,
            trades: Vec::new(),
            n_ticks: 0,
            n_bars: 0,
            date_from_ms: 0,
            date_to_ms: 0,
            warmup_bars: 0,
            warmup_from_ms: 0,
            warmup_to_ms: 0,
            warmup_pending: None,
        })
    }

    /// Guarda las velas cerradas agregadas (para comparar con barras).
    pub fn collect_bars(mut self, collect: bool) -> Self {
        self.collect_bars = collect;
        self
    }

    /// Calienta los indicadores con velas anteriores al periodo de ticks
    /// sin operar en ese tramo (2026-12-30: sin esto, ATR 12 + media 52 en
    /// H4 tardaba unas dos semanas en poder operar y MT5, que usa su
    /// historial previo, operaba desde enero; la paridad no cuadraba).
    pub fn warm_up(&mut self, bars: &[Bar]) {
        let Some(engine) = self.signals.as_mut() else { return };
        for bar in bars {
            let (signal, atr) = engine.push(bar);
            if self.warmup_bars == 0 {
                self.warmup_from_ms = bar.time * 1000;
            }
            self.warmup_bars += 1;
            self.warmup_to_ms = bar.time * 1000 + self.aggregator.bucket_ms();
            self.warmup_pending = if signal != Signal::None {
                Some((signal, atr, self.warmup_to_ms))
            } else {
                None
            };
        }
    }

    /// Encola una señal como si la hubiera dado la vela que acaba de
    /// cerrar: se ejecuta en el próximo tick que llegue.
    #[cfg(test)]
    pub fn queue_signal(&mut self, signal: Signal, atr: f64) {
        if signal != Signal::None {
            self.pending = Some((signal, atr));
        }
    }

    fn on_closed_bar(&mut self, bar: Bar) {
        self.n_bars += 1;
        if self.collect_bars {
            self.bars.push(bar);
        }
        if let Some(engine) = self.signals.as_mut() {
            let (signal, atr) = engine.push(&bar);
            if signal != Signal::None {
                self.pending = Some((signal, atr));
            }
        }
    }

    pub fn push_tick(&mut self, tick: &Tick) {
        if self.n_ticks == 0 {
            self.date_from_ms = tick.time_ms;
            if let Some((signal, atr, fin_calentamiento)) = self.warmup_pending.take() {
                // Solo si el calentamiento llega hasta justo antes de los
                // ticks: un hueco de más de 4 días (fin de semana largo o
                // festivo) ya no es la vela anterior que vería MT5.
                if tick.time_ms >= fin_calentamiento
                    && tick.time_ms - fin_calentamiento <= 4 * 86_400_000 {
                    self.pending = Some((signal, atr));
                }
            }
        }
        self.n_ticks += 1;
        self.date_to_ms = tick.time_ms;

        // 1) ¿este tick ya pertenece a la vela siguiente? Entonces la vela
        //    en curso ha cerrado por tiempo, aunque el tick solo traiga ask:
        //    se cierra, se evalúa la señal y este mismo tick la ejecuta.
        if let Some(end_ms) = self.aggregator.current_bucket_end_ms() {
            if tick.time_ms >= end_ms {
                if let Some(bar) = self.aggregator.take_current() {
                    self.on_closed_bar(bar);
                }
            }
        }

        // 2) posición abierta: excursiones, trailing y stop/objetivo al
        //    precio de este tick (tras el hueco si lo hay)
        let mut cerro_en_este_tick = false;
        if let Some(pos) = self.pos.as_mut() {
            let (adverso, favorable) = match pos.dir {
                Direction::Long => (pos.entry_price - tick.bid, tick.bid - pos.entry_price),
                Direction::Short => (tick.ask - pos.entry_price, pos.entry_price - tick.ask),
            };
            if adverso > pos.mae_px { pos.mae_px = adverso; }
            if favorable > pos.mfe_px { pos.mfe_px = favorable; }
            if pos.trailing_dist > 0.0 {
                pos.stop = match pos.dir {
                    Direction::Long => pos.stop.max(tick.bid - pos.trailing_dist),
                    Direction::Short => pos.stop.min(tick.ask + pos.trailing_dist),
                };
            }
            let toca_stop = match pos.dir {
                Direction::Long => tick.bid <= pos.stop,
                Direction::Short => tick.ask >= pos.stop,
            };
            let toca_take = pos.take.map_or(false, |take| match pos.dir {
                Direction::Long => tick.bid >= take,
                Direction::Short => tick.ask <= take,
            });
            if toca_stop || toca_take {
                let motivo = if toca_stop {
                    if pos.trailing_dist > 0.0 && pos.stop != pos.stop_inicial {
                        ExitReason::TrailingStop
                    } else {
                        ExitReason::StopLoss
                    }
                } else {
                    ExitReason::TakeProfit
                };
                // al precio del tick que lo toca, sin slippage añadido: el
                // hueco, si lo hay, ya está en ese precio
                let px = match pos.dir {
                    Direction::Long => tick.bid,
                    Direction::Short => tick.ask,
                };
                let mid = (tick.bid + tick.ask) / 2.0;
                let medio_spread = (tick.ask - tick.bid) / 2.0;
                self.close_position(px, mid, medio_spread, 0.0, tick.time_ms, motivo);
                cerro_en_este_tick = true;
            }
        }

        // 3) señal pendiente de la vela cerrada: salida por señal o entrada,
        //    a mercado en este tick. Si el stop/objetivo ya cerró en este
        //    tick, la señal se descarta (no se reentra en el mismo tick).
        if let Some((signal, atr)) = self.pending.take() {
            if !cerro_en_este_tick {
                match (&self.pos, signal) {
                    (Some(pos), s) if s == Signal::exit(pos.dir) => {
                        let signo = pos.dir.sign();
                        let slip = self.cfg.slippage * self.cfg.pip_size;
                        let px = match pos.dir {
                            Direction::Long => tick.bid - slip,
                            Direction::Short => tick.ask + slip,
                        };
                        let _ = signo;
                        let mid = (tick.bid + tick.ask) / 2.0;
                        let medio_spread = (tick.ask - tick.bid) / 2.0;
                        self.close_position(px, mid, medio_spread, slip, tick.time_ms, ExitReason::Signal);
                    }
                    (None, Signal::EnterLong) => self.open_position(Direction::Long, tick, atr),
                    (None, Signal::EnterShort) => self.open_position(Direction::Short, tick, atr),
                    // señal de entrada con posición abierta: se ignora, sin
                    // reversión automática, igual que en barras
                    _ => {}
                }
            }
        }

        // 4) el tick alimenta la vela en curso (solo cambios de bid, como MT5)
        if let Some(bar) = self.aggregator.push(tick) {
            self.on_closed_bar(bar);
        }
    }

    fn open_position(&mut self, dir: Direction, tick: &Tick, atr: f64) {
        let signo = dir.sign();
        let slip = self.cfg.slippage * self.cfg.pip_size;
        // compra paga el ask, venta vende al bid; slippage en contra.
        // El spread real ya está en el bid/ask: no se suma el modelado.
        let px = match dir {
            Direction::Long => tick.ask + slip,
            Direction::Short => tick.bid - slip,
        };
        let dist_sl = if atr.is_nan() {
            30.0 * self.cfg.pip_size
        } else {
            atr * self.cfg.sl_atr_mult
        };
        let stop = px - signo * dist_sl;
        let take = if atr.is_nan() || self.cfg.tp_atr_mult <= 0.0 {
            None
        } else {
            Some(px + signo * atr * self.cfg.tp_atr_mult)
        };
        let trailing_dist = if self.cfg.trailing_atr_mult > 0.0 && !atr.is_nan() {
            atr * self.cfg.trailing_atr_mult
        } else {
            0.0
        };
        self.pos = Some(Position {
            dir,
            entry_price: px,
            entry_mid: (tick.bid + tick.ask) / 2.0,
            entry_spread: (tick.ask - tick.bid) / 2.0,
            entry_slip: slip,
            entry_time_ms: tick.time_ms,
            stop,
            stop_inicial: stop,
            take,
            trailing_dist,
            mae_px: 0.0,
            mfe_px: 0.0,
            entry_bar: self.n_bars,
        });
    }

    fn close_position(
        &mut self,
        px: f64,
        ref_px: f64,
        spread_out: f64,
        slip_out: f64,
        time_ms: i64,
        motivo: ExitReason,
    ) {
        let Some(pos) = self.pos.take() else { return };
        let signo = pos.dir.sign();
        let unit_value = self.cfg.unit_value() * self.cfg.fixed_lots;
        let commission = self.cfg.commission_per_lot * self.cfg.fixed_lots;
        // swap de la dirección por cada noche con la posición abierta,
        // mismo criterio que en barras (días de la hora servidor)
        let noches = ((time_ms / 1000).div_euclid(86_400)
            - (pos.entry_time_ms / 1000).div_euclid(86_400))
        .max(0);
        let swap = if noches > 0 {
            let tarifa = match pos.dir {
                Direction::Long => self.cfg.swap_long,
                Direction::Short => self.cfg.swap_short,
            };
            tarifa * noches as f64 * self.cfg.fixed_lots
        } else {
            0.0
        };
        // el neto es el cálculo de siempre; el desglose (R1.2) lo itemiza:
        // bruto a precio medio menos spread, slippage, comisión y swap
        let profit = signo * (px - pos.entry_price) * unit_value - commission - swap;
        let costs = TradeCosts {
            gross_profit: signo * (ref_px - pos.entry_mid) * unit_value,
            spread: (pos.entry_spread + spread_out) * unit_value,
            slippage: (pos.entry_slip + slip_out) * unit_value,
            commission,
            swap,
        };
        self.trades.push(Trade {
            direction: pos.dir,
            open_time: pos.entry_time_ms / 1000,
            open_time_ms: pos.entry_time_ms,
            open_price: pos.entry_price,
            close_time: time_ms / 1000,
            close_time_ms: time_ms,
            close_price: px,
            profit,
            costs: Some(costs),
            bars: (self.n_bars - pos.entry_bar).max(0) as u32,
            stop_loss: Some(pos.stop_inicial),
            take_profit: pos.take,
            exit_reason: motivo,
            mae: pos.mae_px,
            mfe: pos.mfe_px,
        });
    }

    pub fn finish(mut self) -> TickBacktestOutput {
        // la última vela en curso cuenta para la comparación con barras,
        // pero su señal no se ejecuta: no hay tick posterior que la ejecute
        if let Some(bar) = self.aggregator.finish() {
            self.n_bars += 1;
            if self.collect_bars {
                self.bars.push(bar);
            }
        }
        let posicion_abierta = self.pos.as_ref().map(|pos| PosicionAbierta {
            direction: pos.dir,
            open_time_ms: pos.entry_time_ms,
            open_price: pos.entry_price,
            stop_loss: pos.stop,
            take_profit: pos.take,
        });
        let mut output = BacktestOutput::default();
        output.trades = self.trades;
        // mismas métricas que en barras, sobre la curva completa
        let completa = metrics::equity_series(&output.trades, self.cfg.initial_balance, usize::MAX);
        output.metrics = metrics::compute(&output.trades, &completa, self.cfg.initial_balance);
        let mut pintada = metrics::equity_series(&output.trades, self.cfg.initial_balance, 500);
        pintada.insert(0, self.cfg.initial_balance);
        pintada.truncate(500);
        output.equity = pintada;
        TickBacktestOutput {
            output,
            n_ticks: self.n_ticks,
            n_bars: self.n_bars,
            date_from_ms: self.date_from_ms,
            date_to_ms: self.date_to_ms,
            posicion_abierta,
            warmup_bars: self.warmup_bars,
            warmup_from_ms: self.warmup_from_ms,
            warmup_to_ms: self.warmup_to_ms,
            bars: self.bars,
        }
    }
}

/// Corrida completa sobre un iterador de ticks en streaming: el iterador
/// puede venir de un generador, del parser MT5 o de leer el .sqt bloque a
/// bloque; los ticks nunca se materializan en un Vec dentro del motor.
#[cfg(test)]
pub fn run_ticks<I: Iterator<Item = Tick>>(
    ticks: I,
    timeframe: &str,
    tmpl: Template,
    params: [f64; 3],
    cfg: &EngineCfg,
    dir: Direction,
    collect_bars: bool,
) -> Result<TickBacktestOutput, String> {
    let mut engine = TickBacktester::new(timeframe, tmpl, params, cfg, dir)?
        .collect_bars(collect_bars);
    for tick in ticks {
        engine.push_tick(&tick);
    }
    Ok(engine.finish())
}

/// Corrida completa de una regla común sobre un iterador de ticks.
#[cfg(test)]
pub fn run_ticks_rule<I: Iterator<Item = Tick>>(
    ticks: I,
    timeframe: &str,
    rule: &Rule,
    cfg: &EngineCfg,
    collect_bars: bool,
) -> Result<TickBacktestOutput, String> {
    let mut engine = TickBacktester::new_rule(timeframe, rule, cfg)?
        .collect_bars(collect_bars);
    for tick in ticks {
        engine.push_tick(&tick);
    }
    Ok(engine.finish())
}

// ── Comparación barras vs ticks ───────────────────────────────────────

/// Resumen comparable de una corrida (barras o ticks).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumenCorrida {
    pub n_trades: u32,
    pub net_profit: f64,
    pub max_dd: f64,
    pub win_rate: f64,
    pub profit_factor: f64,
}

impl ResumenCorrida {
    fn de(output: &BacktestOutput) -> Self {
        Self {
            n_trades: output.metrics.n_trades,
            net_profit: output.metrics.net_profit,
            max_dd: output.metrics.max_dd,
            win_rate: output.metrics.win_rate,
            profit_factor: output.metrics.profit_factor,
        }
    }
}

/// Cuánto cambia el resultado al mirar tick a tick frente a solo velas,
/// para la misma estrategia y el mismo periodo. Prepara la paridad MT5:
/// si aquí ya difiere mucho, el reporte de Strategy Tester también diferirá
/// del backtest en barras.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComparacionBarrasTicks {
    pub barras: ResumenCorrida,
    pub ticks: ResumenCorrida,
    /// Beneficio neto en ticks menos en barras.
    pub diferencia_neto: f64,
    /// Operaciones en ticks menos en barras.
    pub diferencia_operaciones: i64,
    /// Explicación en español sencillo para la interfaz.
    pub texto: String,
}

pub fn compare_bars_ticks(
    barras: &BacktestOutput,
    ticks: &BacktestOutput,
) -> ComparacionBarrasTicks {
    let b = ResumenCorrida::de(barras);
    let t = ResumenCorrida::de(ticks);
    let diferencia_neto = t.net_profit - b.net_profit;
    let diferencia_operaciones = t.n_trades as i64 - b.n_trades as i64;
    let texto = format!(
        "En velas: {} operaciones y {:.2} de beneficio neto (drawdown máximo {:.1} %). \
         Sobre ticks: {} operaciones y {:.2} (drawdown máximo {:.1} %). \
         La diferencia es de {:+.2} en beneficio y {:+} operaciones. \
         En ambas la señal de la vela cerrada se ejecuta al abrir la siguiente; \
         lo que cambia es la ejecución: sobre ticks manda el bid/ask real y el stop \
         se ejecuta tras el hueco si lo hay, como haría el EA en MT5.",
        b.n_trades, b.net_profit, b.max_dd,
        t.n_trades, t.net_profit, t.max_dd,
        diferencia_neto, diferencia_operaciones,
    );
    ComparacionBarrasTicks {
        barras: b,
        ticks: t,
        diferencia_neto,
        diferencia_operaciones,
        texto,
    }
}

/// Comparación completa para una regla común, con el mismo calentamiento
/// que la corrida sobre ticks: las velas previas calientan indicadores pero
/// sus operaciones no cuentan, porque quedan fuera del periodo comparado.
pub fn compare_with_bars_rule_warmup(
    tick_output: &TickBacktestOutput,
    rule: &Rule,
    cfg: &EngineCfg,
    warmup: &[Bar],
) -> ComparacionBarrasTicks {
    let mut todas: Vec<Bar> = warmup.to_vec();
    todas.extend(tick_output.bars.iter().copied());
    let mut barras = backtest::run_rule(&todas, rule, cfg).unwrap_or_default();
    if !warmup.is_empty() {
        let desde = tick_output.date_from_ms / 1000;
        barras.trades.retain(|t| t.open_time >= desde);
        let completa = metrics::equity_series(
            &barras.trades, cfg.initial_balance, usize::MAX);
        barras.metrics = metrics::compute(&barras.trades, &completa, cfg.initial_balance);
    }
    compare_bars_ticks(&barras, &tick_output.output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::rules::evaluate_dir;

    // Configuración común de las cifras a mano: 0,1 lotes × 100 000 =
    // 10 000 unidades, ATR 0,0010, stop 2×ATR = 0,0020, objetivo 3×ATR =
    // 0,0030, sin comisión ni slippage salvo que el test diga otra cosa.
    // El spread modelado se pone imposible (99 pips) a propósito: con ticks
    // reales no debe cobrarse, ya está en el bid/ask.
    fn cfg_h4() -> EngineCfg {
        let mut cfg = EngineCfg::default();
        cfg.spread = 99.0;
        cfg.slippage = 0.0;
        cfg.commission_per_lot = 0.0;
        cfg.fixed_lots = 0.1;
        cfg
    }

    const T0: i64 = 1_700_006_400_000; // medianoche UTC en ms, alineada a h1

    fn tick(seg: i64, bid: f64, ask: f64) -> Tick {
        Tick {
            time_ms: T0 + seg * 1000,
            bid,
            ask,
            bid_changed: true,
            ask_changed: true,
            flags: Some(6),
        }
    }

    /// Calentamiento (2026-12-30): con velas previas los indicadores ya
    /// tienen historial al empezar los ticks, como en MT5; sin ellas la
    /// misma señal temprana no puede darse. En el tramo de calentamiento
    /// no se opera.
    #[test]
    fn calentamiento_con_velas_previas_permite_operar_al_empezar_los_ticks() {
        use crate::engine::rule::Condition;
        let rule = Rule::new(Direction::Long, vec![
            Condition::PriceVsSma { period: 20 },
        ]).unwrap();
        // 30 velas h1 planas y la última cruza por encima de la SMA 20
        let t0 = T0 / 1000;
        let warmup: Vec<Bar> = (0..31).map(|i| {
            let c: f64 = if i == 30 { 1.1050 } else { 1.1000 };
            Bar { time: t0 - (31 - i) * 3600, open: 1.1000, high: c.max(1.1000),
                  low: 1.0998, close: c, volume: 100.0 }
        }).collect();
        let mut e = TickBacktester::new_rule("h1", &rule, &cfg_h4()).unwrap();
        e.warm_up(&warmup);
        // primer tick al abrir la vela siguiente; luego cae y toca el stop
        e.push_tick(&tick(10, 1.1050, 1.1052));
        e.push_tick(&tick(20, 1.0900, 1.0902));
        let out = e.finish();
        assert_eq!(out.warmup_bars, 31);
        assert_eq!(out.output.trades.len(), 1,
            "la señal de la última vela de calentamiento entra en el primer tick");
        assert!(out.output.trades[0].open_time_ms >= T0);

        // Sin calentamiento, los mismos ticks no dan ninguna operación:
        // la SMA 20 aún no tiene historial.
        let mut e = TickBacktester::new_rule("h1", &rule, &cfg_h4()).unwrap();
        e.push_tick(&tick(10, 1.1050, 1.1052));
        e.push_tick(&tick(20, 1.0900, 1.0902));
        let out = e.finish();
        assert_eq!(out.warmup_bars, 0);
        assert_eq!(out.output.trades.len(), 0);
    }

    #[test]
    fn compra_entra_al_ask_y_sale_al_bid_con_spread_real() {
        // señal de compra: entra en el primer tick al ask 1,1002 (no al bid
        // ni con el spread modelado de 99 pips). Stop 1,0982, objetivo
        // 1,1032. Salida por señal al bid 1,1030.
        // P&L = (1,1030 - 1,1002) × 10 000 = 28,00.
        let mut e = TickBacktester::new_manual("h1", &cfg_h4()).unwrap();
        e.queue_signal(Signal::EnterLong, 0.0010);
        e.push_tick(&tick(10, 1.1000, 1.1002));
        e.push_tick(&tick(20, 1.1010, 1.1012));
        e.queue_signal(Signal::ExitLong, 0.0010);
        e.push_tick(&tick(30, 1.1030, 1.1032));
        let out = e.finish();
        assert_eq!(out.output.trades.len(), 1);
        let t = &out.output.trades[0];
        assert_eq!(t.direction, Direction::Long);
        assert!((t.open_price - 1.1002).abs() < 1e-9, "entrada al ask {}", t.open_price);
        assert!((t.stop_loss.unwrap() - 1.0982).abs() < 1e-9);
        assert!((t.take_profit.unwrap() - 1.1032).abs() < 1e-9);
        assert!((t.close_price - 1.1030).abs() < 1e-9, "salida al bid {} en {} (entrada {})", t.close_price, t.close_time_ms, t.open_time_ms);
        assert!((t.profit - 28.00).abs() < 1e-6, "P&L {}", t.profit);
        assert_eq!(t.open_time_ms, T0 + 10_000);
        assert_eq!(t.close_time_ms, T0 + 30_000);
        assert_eq!(t.exit_reason, ExitReason::Signal);
        assert!(out.posicion_abierta.is_none());
    }

    #[test]
    fn venta_espejo_entra_al_bid_y_sale_al_ask() {
        // venta: entra al bid 1,1000, stop encima 1,1020, objetivo debajo
        // 1,0970. Salida por señal recomprando al ask 1,0972.
        // P&L = (1,1000 - 1,0972) × 10 000 = 28,00.
        let mut e = TickBacktester::new_manual("h1", &cfg_h4()).unwrap();
        e.queue_signal(Signal::EnterShort, 0.0010);
        e.push_tick(&tick(10, 1.1000, 1.1002));
        e.queue_signal(Signal::ExitShort, 0.0010);
        e.push_tick(&tick(30, 1.0970, 1.0972));
        let out = e.finish();
        assert_eq!(out.output.trades.len(), 1);
        let t = &out.output.trades[0];
        assert_eq!(t.direction, Direction::Short);
        assert!((t.open_price - 1.1000).abs() < 1e-9, "entrada al bid {}", t.open_price);
        assert!((t.stop_loss.unwrap() - 1.1020).abs() < 1e-9, "stop encima");
        assert!((t.take_profit.unwrap() - 1.0970).abs() < 1e-9, "objetivo debajo");
        assert!((t.close_price - 1.0972).abs() < 1e-9, "salida al ask {}", t.close_price);
        assert!((t.profit - 28.00).abs() < 1e-6, "P&L {}", t.profit);
    }

    #[test]
    fn stop_con_hueco_se_ejecuta_tras_el_hueco_no_al_nivel() {
        // compra a 1,1002 con stop 1,0982. El precio salta de 1,0990 a
        // 1,0950 sin ticks intermedios: la salida es al bid tras el hueco,
        // 1,0950, no al nivel del stop.
        // P&L = (1,0950 - 1,1002) × 10 000 = -52,00 (en barras serían
        // -20,00 y algo: el nivel con slippage).
        let mut e = TickBacktester::new_manual("h1", &cfg_h4()).unwrap();
        e.queue_signal(Signal::EnterLong, 0.0010);
        e.push_tick(&tick(10, 1.1000, 1.1002));
        e.push_tick(&tick(20, 1.0990, 1.0992));
        e.push_tick(&tick(30, 1.0950, 1.0952));
        let out = e.finish();
        assert_eq!(out.output.trades.len(), 1);
        let t = &out.output.trades[0];
        assert!((t.close_price - 1.0950).abs() < 1e-9, "salida tras el hueco {}", t.close_price);
        assert!((t.profit - (-52.00)).abs() < 1e-6, "P&L {}", t.profit);
        assert_eq!(t.exit_reason, ExitReason::StopLoss);
    }

    #[test]
    fn objetivo_tick_a_tick_al_precio_del_tick_que_lo_toca() {
        // compra a 1,1002, objetivo 1,1032. Un tick con bid 1,1035 lo supera:
        // se sale a 1,1035, mejor que el nivel.
        // P&L = (1,1035 - 1,1002) × 10 000 = 33,00.
        let mut e = TickBacktester::new_manual("h1", &cfg_h4()).unwrap();
        e.queue_signal(Signal::EnterLong, 0.0010);
        e.push_tick(&tick(10, 1.1000, 1.1002));
        e.push_tick(&tick(20, 1.1020, 1.1022));
        e.push_tick(&tick(30, 1.1035, 1.1037));
        let out = e.finish();
        let t = &out.output.trades[0];
        assert!((t.close_price - 1.1035).abs() < 1e-9);
        assert!((t.profit - 33.00).abs() < 1e-6, "P&L {}", t.profit);
        assert_eq!(t.exit_reason, ExitReason::TakeProfit);
    }

    #[test]
    fn trailing_tick_a_tick_solo_se_mueve_a_favor() {
        // trailing 1×ATR = 0,0010, sin objetivo. Compra a 1,1002 (stop
        // inicial 1,0982). El bid sube a 1,1020: el stop trailing sube a
        // 1,1010. El bid cae a 1,1009: lo toca y se sale a 1,1009.
        // P&L = (1,1009 - 1,1002) × 10 000 = 7,00.
        let mut cfg = cfg_h4();
        cfg.tp_atr_mult = 0.0;
        cfg.trailing_atr_mult = 1.0;
        let mut e = TickBacktester::new_manual("h1", &cfg).unwrap();
        e.queue_signal(Signal::EnterLong, 0.0010);
        e.push_tick(&tick(10, 1.1000, 1.1002));
        e.push_tick(&tick(20, 1.1020, 1.1022));
        e.push_tick(&tick(30, 1.1015, 1.1017)); // no toca el stop 1,1010
        e.push_tick(&tick(40, 1.1009, 1.1011));
        let out = e.finish();
        assert_eq!(out.output.trades.len(), 1);
        let t = &out.output.trades[0];
        assert!((t.close_price - 1.1009).abs() < 1e-9);
        assert!((t.profit - 7.00).abs() < 1e-6, "P&L {}", t.profit);
        assert_eq!(t.exit_reason, ExitReason::TrailingStop);
    }

    #[test]
    fn slippage_solo_en_ejecuciones_a_mercado() {
        // slippage 0,5 pips = 0,00005. Compra: entra al ask + slippage
        // (1,10025) y sale por señal al bid - slippage (1,10295).
        // P&L = (1,10295 - 1,10025) × 10 000 = 27,00.
        let mut cfg = cfg_h4();
        cfg.slippage = 0.5;
        let mut e = TickBacktester::new_manual("h1", &cfg).unwrap();
        e.queue_signal(Signal::EnterLong, 0.0010);
        e.push_tick(&tick(10, 1.1000, 1.1002));
        e.queue_signal(Signal::ExitLong, 0.0010);
        e.push_tick(&tick(30, 1.1030, 1.1032));
        let out = e.finish();
        let t = &out.output.trades[0];
        assert!((t.open_price - 1.10025).abs() < 1e-9);
        assert!((t.close_price - 1.10295).abs() < 1e-9);
        assert!((t.profit - 27.00).abs() < 1e-6, "P&L {}", t.profit);
    }

    #[test]
    fn desglose_de_costes_en_ticks_compra_y_venta() {
        // R1.2: neto = bruto - (spread + slippage + comisión + swap), con el
        // bruto a precio medio (mid) de los ticks de entrada y salida.
        // Compra: mid 1,1001 -> 1,1031 = bruto 30,00. Venta espejo:
        // mid 1,1001 -> 1,0971 = bruto 30,00. En ambas: spread medio +
        // medio = 2,00; slippage 0,5 + 0,5 pips = 1,00; comisión 0,70;
        // swap una noche 0,50. Total 4,20 y neto 25,80.
        for (entrada, salida, bid_salida, ask_salida) in [
            (Signal::EnterLong, Signal::ExitLong, 1.1030, 1.1032),
            (Signal::EnterShort, Signal::ExitShort, 1.0970, 1.0972),
        ] {
            let mut cfg = cfg_h4();
            cfg.slippage = 0.5;
            cfg.commission_per_lot = 7.0;
            cfg.swap_long = 5.0;
            cfg.swap_short = 5.0;
            let mut e = TickBacktester::new_manual("h1", &cfg).unwrap();
            e.queue_signal(entrada, 0.0010);
            e.push_tick(&tick(10, 1.1000, 1.1002));
            e.queue_signal(salida, 0.0010);
            // salida al día siguiente: una noche de swap
            e.push_tick(&tick(90_000, bid_salida, ask_salida));
            let out = e.finish();
            assert_eq!(out.output.trades.len(), 1);
            let t = &out.output.trades[0];
            let c = t.costs.expect("desglose presente en operaciones nuevas");
            assert!((c.gross_profit - 30.00).abs() < 1e-6, "bruto {}", c.gross_profit);
            assert!((c.spread - 2.00).abs() < 1e-6, "spread {}", c.spread);
            assert!((c.slippage - 1.00).abs() < 1e-6, "slippage {}", c.slippage);
            assert!((c.commission - 0.70).abs() < 1e-6, "comisión {}", c.commission);
            assert!((c.swap - 0.50).abs() < 1e-6, "swap {}", c.swap);
            assert!((t.profit - (c.gross_profit - c.total())).abs() < 1e-6);
            assert!((t.profit - 25.80).abs() < 1e-6, "neto {}", t.profit);
            assert!((out.output.metrics.total_costs.unwrap() - 4.20).abs() < 1e-6);
        }
    }

    #[test]
    fn senal_de_vela_cerrada_se_ejecuta_en_el_primer_tick_posterior() {
        // Ruptura lookback 5 en m1, un tick por minuto con bid = cierre.
        // Cierres planos en 1,1000 y la vela 10 cierra en 1,1010, por encima
        // del máximo de las 5 anteriores: señal de compra al cerrar la vela
        // 10, ejecutada en el tick de la vela 11 al ask 1,1014. No en la
        // propia vela 10, que es lo que hace el motor en barras.
        let cfg = cfg_h4();
        let mut ticks: Vec<Tick> = Vec::new();
        for i in 0..20i64 {
            let bid = if i < 10 { 1.1000 } else if i == 10 { 1.1010 } else { 1.1012 };
            ticks.push(Tick {
                time_ms: T0 + i * 60_000,
                bid,
                ask: bid + 0.0002,
                bid_changed: true,
                ask_changed: true,
                flags: Some(6),
            });
        }
        let out = run_ticks(
            ticks.into_iter(), "m1", Template::AtrBreakout, [5.0, 2.0, 3.0],
            &cfg, Direction::Long, true,
        ).unwrap();
        // la posición sigue abierta al final (sin objetivo por ATR aún sin
        // calentar y sin señal de salida): se informa, no se fuerza cierre
        assert_eq!(out.output.trades.len(), 0);
        let abierta = out.posicion_abierta.expect("posición abierta al final");
        assert_eq!(abierta.open_time_ms, T0 + 11 * 60_000, "primer tick tras el cierre");
        assert!((abierta.open_price - 1.1014).abs() < 1e-9, "ask del tick {}", abierta.open_price);
        assert_eq!(out.n_ticks, 20);
        assert_eq!(out.bars.len(), 20);
    }

    #[test]
    fn senales_incrementales_equivalen_a_las_de_barras() {
        // serie determinista con onda y deriva; las tres plantillas y las
        // dos direcciones deben dar las mismas señales vela a vela que
        // evaluate_dir sobre la serie completa
        let bars: Vec<Bar> = (0..300).map(|i| {
            let w = i as f64 / 17.0;
            let base = 1.1000 + i as f64 * 0.00003 + (w * core::f64::consts::TAU).sin() * 0.0012;
            let close = base + ((i * 37 % 11) as f64 - 5.0) * 0.00007;
            Bar {
                time: 1_700_006_400 + i as i64 * 3600,
                open: base,
                high: base.max(close) + 0.0004,
                low: base.min(close) - 0.0004,
                close,
                volume: 100.0,
            }
        }).collect();
        let cfg = EngineCfg::default();
        for (tmpl, params) in [
            (Template::MaCross, [5.0, 20.0, 0.0]),
            (Template::RsiReversion, [14.0, 40.0, 60.0]),
            (Template::AtrBreakout, [20.0, 2.0, 3.0]),
        ] {
            for dir in [Direction::Long, Direction::Short] {
                let esperado = evaluate_dir(tmpl, params, &bars, &cfg, dir);
                let mut engine = RuleEvaluator::new(
                    Rule::from_template(tmpl, params, dir)).unwrap();
                let obtenido: Vec<Signal> = bars.iter().map(|b| engine.push(b).0).collect();
                assert_eq!(obtenido, esperado, "{tmpl:?} {dir:?}");
                assert!(esperado.iter().any(|s| *s != Signal::None),
                    "{tmpl:?} {dir:?} debería generar alguna señal en la serie");
            }
        }
    }

    #[test]
    fn regla_de_3_condiciones_en_ticks_con_pnl_a_mano() {
        // La misma idea que el test en barras de rule.rs, sobre ticks:
        // velas h1 planas en 1,1000; la 55 cierra en 1,1010 y las 3
        // condiciones dan compra. En ticks la señal se ejecuta en el
        // primer tick tras el cierre: apertura de la 56, ask 1,1022.
        // La 57 cierra en 1,0990 (salida por señal) y se sale en el primer
        // tick de la 58, bid 1,1030.
        // P&L = (1,1030 - 1,1022) x 10 000 = 8,00.
        let mut rule = Rule::new(Direction::Long, vec![
            Condition::PriceVsEma { period: 2 },
            Condition::PriceVsSma { period: 3 },
            Condition::Breakout { lookback: 5 },
        ]).unwrap();
        rule.exit = ExitManagement { sl_atr_mult: 20.0, tp_atr_mult: 0.0, trailing_atr_mult: 0.0 };
        let mut ticks: Vec<Tick> = Vec::new();
        for hora in 0..60i64 {
            let (apertura, cierre) = match hora {
                55 => (1.1000, 1.1010),
                56 => (1.1020, 1.1020),
                57 => (1.1030, 1.0990),
                58 => (1.1030, 1.1030),
                _ => (1.1000, 1.1000),
            };
            // ticks intermedios con rango para que el ATR no sea cero y
            // el stop de 20 ATR no interfiera con la salida por señal
            for (min, bid) in [(0i64, apertura), (30, apertura + 0.001),
                               (45, apertura - 0.001), (59, cierre)] {
                ticks.push(Tick {
                    time_ms: T0 + hora * 3_600_000 + min * 60_000,
                    bid,
                    ask: bid + 0.0002,
                    bid_changed: true,
                    ask_changed: true,
                    flags: Some(6),
                });
            }
        }
        let out = run_ticks_rule(ticks.into_iter(), "h1", &rule, &cfg_h4(), true).unwrap();
        assert_eq!(out.output.trades.len(), 1, "una operación: {:?}", out.output.trades);
        let t = &out.output.trades[0];
        assert!((t.open_price - 1.1022).abs() < 1e-9, "entrada al ask {}", t.open_price);
        assert!((t.close_price - 1.1030).abs() < 1e-9, "salida al bid {} en {} (entrada {})", t.close_price, t.close_time_ms, t.open_time_ms);
        assert!((t.profit - 8.00).abs() < 1e-6, "P&L {}", t.profit);
        assert_eq!(t.exit_reason, ExitReason::Signal);
        // y las señales incrementales de la regla combinada son las mismas
        // que evaluar la serie de velas de una vez (barras y ticks comparten
        // evaluador, sin mirar el futuro)
        let esperado = evaluate_rule(&rule, &out.bars).unwrap();
        let mut engine = RuleEvaluator::new(rule.clone()).unwrap();
        let obtenido: Vec<Signal> = out.bars.iter().map(|b| engine.push(b).0).collect();
        assert_eq!(obtenido, esperado);
        assert!(esperado.iter().any(|s| *s == Signal::EnterLong));
        assert!(esperado.iter().any(|s| *s == Signal::ExitLong));
    }

    #[test]
    fn comparacion_barras_vs_ticks_refleja_la_diferencia() {
        let mut barras = BacktestOutput::default();
        barras.metrics.n_trades = 10;
        barras.metrics.net_profit = 100.0;
        barras.metrics.max_dd = 5.0;
        let mut ticks = BacktestOutput::default();
        ticks.metrics.n_trades = 9;
        ticks.metrics.net_profit = 80.0;
        ticks.metrics.max_dd = 7.0;
        let cmp = compare_bars_ticks(&barras, &ticks);
        assert_eq!(cmp.diferencia_operaciones, -1);
        assert!((cmp.diferencia_neto - (-20.0)).abs() < 1e-9);
        assert!(cmp.texto.contains("En velas: 10 operaciones"));
        assert!(cmp.texto.contains("Sobre ticks: 9 operaciones"));
        assert!(cmp.texto.contains("-20.00") || cmp.texto.contains("-20,00") || cmp.texto.contains("+-20"));
    }

    #[test]
    fn streaming_sin_materializar_los_ticks() {
        // generador de 2 millones de ticks: el motor los consume de uno en
        // uno desde el iterador, sin Vec de ticks en ningún sitio
        let cfg = cfg_h4();
        let mut n: i64 = 0;
        let ticks = std::iter::from_fn(move || {
            n += 1;
            if n > 2_000_000 {
                return None;
            }
            let bid = 1.1000 + ((n % 1000) as f64) * 0.000001;
            Some(Tick {
                time_ms: T0 + n * 100,
                bid,
                ask: bid + 0.0002,
                bid_changed: true,
                ask_changed: true,
                flags: Some(6),
            })
        });
        let out = run_ticks(
            ticks, "m1", Template::MaCross, [5.0, 20.0, 0.0],
            &cfg, Direction::Long, false,
        ).unwrap();
        assert_eq!(out.n_ticks, 2_000_000);
        assert!(out.bars.is_empty(), "sin collect_bars no se guardan velas");
        assert!(out.n_bars > 3_000);
    }
}
