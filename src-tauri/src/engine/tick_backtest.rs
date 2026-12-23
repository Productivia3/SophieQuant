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
//!   OnTick de un EA de MT5). En barras, en cambio, la señal de la vela i se
//!   ejecuta en la apertura de la propia vela i: es el comportamiento
//!   histórico del motor en barras y no se ha cambiado, pero conviene
//!   saberlo al comparar ambos resultados.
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
//! - Si al acabar los ticks queda una posición abierta, no se fuerza su
//!   cierre: queda fuera de las operaciones y se informa aparte, igual que
//!   el motor en barras deja abierta la última posición.
//!
//! Todo es en streaming: los ticks llegan por iterador/callback (desde el
//! .sqt o el parser MT5) y nunca se cargan años de ticks en memoria. Las
//! velas cerradas solo se guardan si se pide (`collect_bars`), para la
//! comparación barras vs ticks; son muchas menos que los ticks.
//!
//! La hora es la del servidor tal cual viene en los ticks, sin convertir
//! zona horaria (decisión D10 pendiente), igual que en el importador.

use std::collections::VecDeque;

use serde::Serialize;

use super::backtest;
use super::metrics;
use super::rules::{Signal, Template};
use super::ticks::{Tick, TickBarAggregator};
use super::types::{BacktestOutput, Bar, Direction, EngineCfg, ExitReason, Trade};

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
    /// Velas cerradas agregadas desde los ticks (solo si se pidieron, para
    /// la comparación con barras). No se serializan: pueden ser muchas.
    #[serde(skip)]
    pub bars: Vec<Bar>,
}

// ── Señales incrementales ─────────────────────────────────────────────
//
// Las plantillas de rules.rs evalúan la serie completa de velas de golpe.
// Aquí las velas llegan de una en una cerradas desde los ticks, así que el
// evaluador mantiene el estado de cada indicador (EMA, SMA, RSI, ATR y la
// ventana de ruptura) y da la señal de la vela que acaba de cerrar. Es la
// misma matemática que indicators.rs/rules.rs; un test de equivalencia
// comprueba que ambas vías dan las mismas señales en las tres plantillas
// y las dos direcciones, para que no se desincronicen en silencio.

struct SignalEngine {
    tmpl: Template,
    params: [f64; 3],
    dir: Direction,
    i: usize, // índice de la próxima vela
    closes: VecDeque<f64>,
    // EMA rápida (MaCross)
    ema_fast: f64,
    ema_seed_sum: f64,
    prev_fast: f64,
    // SMA lenta (MaCross): suma de la ventana
    sma_sum: f64,
    prev_slow: f64,
    // RSI (RsiReversion)
    rsi_avg_gain: f64,
    rsi_avg_loss: f64,
    rsi_seed_gain: f64,
    rsi_seed_loss: f64,
    prev_rsi: f64,
    // ATR(14) para stop/objetivo/trailing, igual que en barras
    atr: f64,
    atr_seed_sum: f64,
    prev_bar: Option<Bar>,
}

impl SignalEngine {
    fn new(tmpl: Template, params: [f64; 3], dir: Direction) -> Self {
        Self {
            tmpl,
            params,
            dir,
            i: 0,
            closes: VecDeque::new(),
            ema_fast: f64::NAN,
            ema_seed_sum: 0.0,
            prev_fast: f64::NAN,
            sma_sum: 0.0,
            prev_slow: f64::NAN,
            rsi_avg_gain: 0.0,
            rsi_avg_loss: 0.0,
            rsi_seed_gain: 0.0,
            rsi_seed_loss: 0.0,
            prev_rsi: f64::NAN,
            atr: f64::NAN,
            atr_seed_sum: 0.0,
            prev_bar: None,
        }
    }

    /// Alimenta una vela cerrada y devuelve (señal de esa vela, ATR vigente).
    fn push(&mut self, bar: &Bar) -> (Signal, f64) {
        let i = self.i;
        self.i += 1;
        let close = bar.close;

        // ventana de cierres: basta el mayor periodo que use la plantilla
        let ventana = match self.tmpl {
            Template::MaCross => (self.params[1].max(3.0) as usize).max(self.params[0].max(2.0) as usize),
            Template::RsiReversion => self.params[0].max(2.0) as usize + 1,
            Template::AtrBreakout => self.params[0].max(5.0) as usize + 1,
        };
        // para la ruptura hacen falta los `lookback` cierres anteriores a i
        let prev_closes: Vec<f64> = self.closes.iter().copied().collect();

        // ── indicadores de esta vela ──
        let fast_period = self.params[0].max(2.0) as usize;
        let fast = if i + 1 < fast_period {
            self.ema_seed_sum += close;
            f64::NAN
        } else if i + 1 == fast_period {
            self.ema_seed_sum += close;
            self.ema_fast = self.ema_seed_sum / fast_period as f64;
            self.ema_fast
        } else {
            let k = 2.0 / (fast_period as f64 + 1.0);
            self.ema_fast = close * k + self.ema_fast * (1.0 - k);
            self.ema_fast
        };

        let slow_period = self.params[1].max(3.0) as usize;
        self.sma_sum += close;
        if self.closes.len() >= slow_period {
            // el cierre que sale de la ventana es el de hace slow_period velas
            if let Some(sale) = prev_closes.get(prev_closes.len().wrapping_sub(slow_period)) {
                if prev_closes.len() >= slow_period {
                    self.sma_sum -= *sale;
                }
            }
        }
        let slow = if i + 1 >= slow_period {
            self.sma_sum / slow_period as f64
        } else {
            f64::NAN
        };

        let rsi_period = self.params[0].max(2.0) as usize;
        let rsi = if i == 0 {
            f64::NAN
        } else {
            let d = close - prev_closes[prev_closes.len() - 1];
            if i <= rsi_period {
                if d > 0.0 { self.rsi_seed_gain += d } else { self.rsi_seed_loss -= d }
                if i == rsi_period {
                    self.rsi_avg_gain = self.rsi_seed_gain / rsi_period as f64;
                    self.rsi_avg_loss = self.rsi_seed_loss / rsi_period as f64;
                    rsi_value(self.rsi_avg_gain, self.rsi_avg_loss)
                } else {
                    f64::NAN
                }
            } else {
                let p = rsi_period as f64;
                self.rsi_avg_gain = (self.rsi_avg_gain * (p - 1.0) + d.max(0.0)) / p;
                self.rsi_avg_loss = (self.rsi_avg_loss * (p - 1.0) + (-d).max(0.0)) / p;
                rsi_value(self.rsi_avg_gain, self.rsi_avg_loss)
            }
        };

        // ATR(14) Wilder, como indicators::atr
        if let Some(prev) = self.prev_bar {
            let tr = (bar.high - bar.low)
                .max((bar.high - prev.close).abs())
                .max((bar.low - prev.close).abs());
            if i <= 14 {
                self.atr_seed_sum += tr;
                if i == 14 {
                    self.atr = self.atr_seed_sum / 14.0;
                }
            } else {
                self.atr = (self.atr * 13.0 + tr) / 14.0;
            }
        }
        self.prev_bar = Some(*bar);

        // ── señal en largo, definición original de cada plantilla ──
        let base = match self.tmpl {
            Template::MaCross => {
                if i >= 1 && !fast.is_nan() && !slow.is_nan()
                    && !self.prev_fast.is_nan() && !self.prev_slow.is_nan()
                {
                    if self.prev_fast <= self.prev_slow && fast > slow {
                        Signal::EnterLong
                    } else if self.prev_fast >= self.prev_slow && fast < slow {
                        Signal::ExitLong
                    } else {
                        Signal::None
                    }
                } else {
                    Signal::None
                }
            }
            Template::RsiReversion => {
                if i >= 1 && !self.prev_rsi.is_nan() && !rsi.is_nan() {
                    if self.prev_rsi >= self.params[1] && rsi < self.params[1] {
                        Signal::EnterLong
                    } else if self.prev_rsi <= self.params[2] && rsi > self.params[2] {
                        Signal::ExitLong
                    } else {
                        Signal::None
                    }
                } else {
                    Signal::None
                }
            }
            Template::AtrBreakout => {
                let lookback = self.params[0].max(5.0) as usize;
                if i >= lookback && prev_closes.len() >= lookback {
                    let ventana_prev = &prev_closes[prev_closes.len() - lookback..];
                    let hh = ventana_prev.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    if close > hh {
                        Signal::EnterLong
                    } else if i > 1 {
                        let ll = ventana_prev.iter().copied().fold(f64::INFINITY, f64::min);
                        if close < ll { Signal::ExitLong } else { Signal::None }
                    } else {
                        Signal::None
                    }
                } else {
                    Signal::None
                }
            }
        };

        self.prev_fast = fast;
        self.prev_slow = slow;
        self.prev_rsi = rsi;
        self.closes.push_back(close);
        while self.closes.len() > ventana.max(slow_period) {
            self.closes.pop_front();
        }

        let signal = match self.dir {
            Direction::Long => base,
            Direction::Short => match base {
                Signal::EnterLong => Signal::ExitShort,
                Signal::ExitLong => Signal::EnterShort,
                other => other,
            },
        };
        (signal, self.atr)
    }
}

fn rsi_value(avg_gain: f64, avg_loss: f64) -> f64 {
    // misma fórmula que indicators::rsi, incluido el caso sin pérdidas
    100.0 - 100.0 / (1.0 + if avg_loss == 0.0 { f64::INFINITY } else { avg_gain / avg_loss })
}

// ── Motor tick ────────────────────────────────────────────────────────

struct Position {
    dir: Direction,
    entry_price: f64,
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
    signals: Option<SignalEngine>,
    collect_bars: bool,
    bars: Vec<Bar>,
    pending: Option<(Signal, f64)>, // señal de vela cerrada + ATR vigente
    pos: Option<Position>,
    trades: Vec<Trade>,
    n_ticks: i64,
    n_bars: i64,
    date_from_ms: i64,
    date_to_ms: i64,
}

impl TickBacktester {
    /// Corrida de una estrategia: señales de su plantilla y dirección.
    pub fn new(
        timeframe: &str,
        tmpl: Template,
        params: [f64; 3],
        cfg: &EngineCfg,
        dir: Direction,
    ) -> Result<Self, String> {
        Ok(Self {
            cfg: cfg.clone(),
            aggregator: TickBarAggregator::new(timeframe)?,
            signals: Some(SignalEngine::new(tmpl, params, dir)),
            collect_bars: false,
            bars: Vec::new(),
            pending: None,
            pos: None,
            trades: Vec::new(),
            n_ticks: 0,
            n_bars: 0,
            date_from_ms: 0,
            date_to_ms: 0,
        })
    }

    /// Corrida con señales inyectadas a mano (`queue_signal`): para tests
    /// con cifras calculadas y escenarios concretos.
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
        })
    }

    /// Guarda las velas cerradas agregadas (para comparar con barras).
    pub fn collect_bars(mut self, collect: bool) -> Self {
        self.collect_bars = collect;
        self
    }

    /// Encola una señal como si la hubiera dado la vela que acaba de
    /// cerrar: se ejecuta en el próximo tick que llegue.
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
                self.close_position(px, tick.time_ms, motivo);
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
                        self.close_position(px, tick.time_ms, ExitReason::Signal);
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

    fn close_position(&mut self, px: f64, time_ms: i64, motivo: ExitReason) {
        let Some(pos) = self.pos.take() else { return };
        let signo = pos.dir.sign();
        let unit_value = self.cfg.unit_value() * self.cfg.fixed_lots;
        let mut profit = signo * (px - pos.entry_price) * unit_value
            - self.cfg.commission_per_lot * self.cfg.fixed_lots;
        // swap de la dirección por cada noche con la posición abierta,
        // mismo criterio que en barras (días de la hora servidor)
        let noches = ((time_ms / 1000).div_euclid(86_400)
            - (pos.entry_time_ms / 1000).div_euclid(86_400))
        .max(0);
        if noches > 0 {
            let swap = match pos.dir {
                Direction::Long => self.cfg.swap_long,
                Direction::Short => self.cfg.swap_short,
            };
            profit -= swap * noches as f64 * self.cfg.fixed_lots;
        }
        self.trades.push(Trade {
            direction: pos.dir,
            open_time: pos.entry_time_ms / 1000,
            open_time_ms: pos.entry_time_ms,
            open_price: pos.entry_price,
            close_time: time_ms / 1000,
            close_time_ms: time_ms,
            close_price: px,
            profit,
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
            bars: self.bars,
        }
    }
}

/// Corrida completa sobre un iterador de ticks en streaming: el iterador
/// puede venir de un generador, del parser MT5 o de leer el .sqt bloque a
/// bloque; los ticks nunca se materializan en un Vec dentro del motor.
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
         Ten en cuenta que no solo cambia la ejecución (bid/ask reales, stops tras el hueco): \
         en velas la señal se ejecuta en la apertura de su propia vela y sobre ticks en el \
         primer tick tras cerrar la vela, como haría el EA en MT5.",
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

/// Comparación completa: corre en barras sobre las velas agregadas desde
/// los propios ticks (mismo periodo y mismos precios) y la contrasta con
/// la corrida sobre ticks ya hecha.
pub fn compare_with_bars(
    tick_output: &TickBacktestOutput,
    tmpl: Template,
    params: [f64; 3],
    cfg: &EngineCfg,
    dir: Direction,
) -> ComparacionBarrasTicks {
    let barras = backtest::run_dir(&tick_output.bars, tmpl, params, cfg, dir);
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
        assert!((t.close_price - 1.1030).abs() < 1e-9, "salida al bid {}", t.close_price);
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
                let mut engine = SignalEngine::new(tmpl, params, dir);
                let obtenido: Vec<Signal> = bars.iter().map(|b| engine.push(b).0).collect();
                assert_eq!(obtenido, esperado, "{tmpl:?} {dir:?}");
                assert!(esperado.iter().any(|s| *s != Signal::None),
                    "{tmpl:?} {dir:?} debería generar alguna señal en la serie");
            }
        }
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
