//! engine/types.rs — tipos compartidos del motor.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bar {
    pub time: i64,   // unix epoch seconds UTC (inicio de barra)
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

/// Dirección de una estrategia/operación. `Long` = compra (gana si el precio
/// sube); `Short` = venta (gana si el precio baja). Las estrategias guardadas
/// antes de H3 no tienen dirección: se interpretan como `Long`, que era el
/// único comportamiento del motor hasta entonces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    #[default]
    Long,
    Short,
}

impl Direction {
    /// +1 en compra, -1 en venta: P&L = signo × (salida - entrada) × unidades.
    pub fn sign(&self) -> f64 {
        match self { Direction::Long => 1.0, Direction::Short => -1.0 }
    }
    pub fn opposite(&self) -> Self {
        match self { Direction::Long => Direction::Short, Direction::Short => Direction::Long }
    }
    /// Nombre canónico guardado en la DB/JSON ("long" | "short").
    pub fn as_str(&self) -> &'static str {
        match self { Direction::Long => "long", Direction::Short => "short" }
    }
    /// Lee el nombre guardado; cualquier valor ausente o desconocido es Long,
    /// para que las estrategias antiguas sigan comportándose como siempre.
    pub fn from_saved(s: Option<&str>) -> Self {
        match s { Some("short") => Direction::Short, _ => Direction::Long }
    }
    /// Etiqueta en español sencillo para la interfaz.
    pub fn label_es(&self) -> &'static str {
        match self { Direction::Long => "Compra", Direction::Short => "Venta" }
    }
}

/// Motivo de cierre de una operación (R1.1: modelo de órdenes explícito).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ExitReason {
    #[default]
    Signal,
    StopLoss,
    TakeProfit,
    TrailingStop,
    /// Cierre forzado al acabar el tramo evaluado: una posición abierta
    /// no puede esconder su pérdida fuera de las métricas.
    EndOfData,
}

/// Desglose de costes de una operación (R1.2), en dinero de cuenta.
///
/// Convención, en sencillo: el beneficio bruto se calcula a precio de
/// referencia sin costes (en barras, la apertura/cierre o el nivel de
/// stop/objetivo; en ticks, el precio medio bid/ask de los ticks de entrada
/// y salida). Cada coste es lo que se pierde frente a ese bruto:
/// - `spread`: medio spread a la entrada y medio a la salida (en barras, el
///   spread modelado de cada ejecución a mercado; en stop/objetivo en
///   barras no hay medio spread de salida porque se ejecuta al nivel; en
///   ticks, medio spread real de cada tick de ejecución).
/// - `slippage`: el deslizamiento aplicado en contra en cada ejecución.
/// - `commission`: comisión por lote de la operación.
/// - `swap`: swap por noche con signo: positivo cuesta, negativo es ingreso
///   del broker y suma a favor.
/// Siempre se cumple: neto = bruto - (spread + slippage + comisión + swap).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TradeCosts {
    pub gross_profit: f64,
    pub spread: f64,
    pub slippage: f64,
    pub commission: f64,
    pub swap: f64,
}

impl TradeCosts {
    pub fn total(&self) -> f64 {
        self.spread + self.slippage + self.commission + self.swap
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Trade {
    pub direction: Direction,
    pub open_time: i64,
    /// Hora exacta de entrada en ms (hora servidor en ticks; en barras,
    /// open_time × 1000). 0 en operaciones antiguas sin registrar.
    pub open_time_ms: i64,
    pub open_price: f64,
    pub close_time: i64,
    pub close_time_ms: i64,
    pub close_price: f64,
    pub profit: f64, // en dinero de cuenta, tras comisiones y spread
    /// Desglose de costes (R1.2). None en operaciones antiguas guardadas
    /// antes del desglose: no disponible, nunca un cero inventado.
    pub costs: Option<TradeCosts>,
    pub bars: u32,
    /// Stop loss vigente al abrir (None en operaciones antiguas sin registrar).
    pub stop_loss: Option<f64>,
    /// Take profit vigente al abrir (None si está desactivado).
    pub take_profit: Option<f64>,
    pub exit_reason: ExitReason,
    /// Maxima excepcion adversa: cuanto se fue en contra la posicion (precio).
    pub mae: f64,
    /// Maxima excepcion favorable: cuanto llego a favor de la posicion (precio).
    pub mfe: f64,
}

/// Parámetros de configuración del backtest (engine_cfg en la DB).
/// Sesión de mercado (horas UTC). El spread real no es el mismo de día.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Session {
    Asia,
    London,
    Ny,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EngineCfg {
    pub initial_balance: f64,
    pub fixed_lots: f64,
    pub spread: f64,        // en pips (si no hay spreads por sesion)
    pub slippage: f64,      // en pips
    pub commission_per_lot: f64,
    pub tick_size: f64,
    pub pip_size: f64,
    /// Unidades por lote: 100 000 en Forex, 50 en un futuro del Dow, 1 en acciones.
    /// El P&L es (precio de salida - precio de entrada) × contract_size × lotes.
    pub contract_size: f64,
    /// Swap del broker: dinero por lote y noche (puede ser negativo).
    pub swap_long: f64,
    pub swap_short: f64,
    /// Spreads por sesion (pips). Si los tres son None, el spread es plano.
    pub spread_asia: Option<f64>,
    pub spread_london: Option<f64>,
    pub spread_ny: Option<f64>,
    // gestión de salida:
    pub sl_atr_mult: f64,   // stop = N × ATR
    pub tp_atr_mult: f64,   // target = M × ATR (0 = desactivado)
    /// Trailing stop = N × ATR desde el mejor precio alcanzado (0 = desactivado,
    /// que es el comportamiento histórico; no cuenta como condición de entrada).
    pub trailing_atr_mult: f64,
}

impl Default for EngineCfg {
    fn default() -> Self {
        Self {
            initial_balance: 10_000.0,
            fixed_lots: 0.1,
            spread: 1.0,
            slippage: 0.5,
            commission_per_lot: 0.0,
            tick_size: 0.00001,
            pip_size: 0.0001,
            contract_size: 100_000.0,
            swap_long: 0.0,
            swap_short: 0.0,
            spread_asia: None,
            spread_london: None,
            spread_ny: None,
            sl_atr_mult: 2.0,
            tp_atr_mult: 3.0,
            trailing_atr_mult: 0.0,
        }
    }
}

impl EngineCfg {
    /// Sesión a la que pertenece una marca de tiempo (UTC).
    pub fn session_of(time: i64) -> Session {
        let hora = ((time % 86_400) + 86_400) % 86_400 / 3_600;
        match hora {
            8..=13 => Session::London,
            14..=20 => Session::Ny,
            _ => Session::Asia,
        }
    }

    /// Spread en pips en un momento concreto (si hay spreads por sesion).
    pub fn spread_pips(&self, time: i64) -> f64 {
        let valor = match EngineCfg::session_of(time) {
            Session::Asia => self.spread_asia,
            Session::London => self.spread_london,
            Session::Ny => self.spread_ny,
        };
        valor.unwrap_or(self.spread)
    }

    /// Valor de un pip por lote (Forex) o unidades por lote (otros).
    pub fn unit_value(&self) -> f64 {
        self.contract_size
    }
}

/// Resultado agregado de un backtest.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Metrics {
    pub net_profit: f64,
    pub gross_profit: f64,
    pub profit_factor: f64,
    pub win_rate: f64,
    pub max_dd: f64,       // % del peak
    pub rdd: f64,          // recovery factor (net / maxDD en dinero)
    pub sharpe: f64,
    pub sortino: f64,
    pub z_score: f64,
    pub r_squared: f64,
    pub n_trades: u32,
    pub avg_trade: f64,
    pub wfe: f64,          // placeholder V1: se calcula en Matriz WF
    /// MAE medio en % del precio de entrada: cuanto se fue en contra la estrategia.
    pub mae_pct: f64,
    /// MFE medio en % del precio de entrada: cuanto llego a favor.
    pub mfe_pct: f64,
    /// Sharpe anualizado sobre retornos DIARIOS (comparable con un equity por
    /// tiempo y con el tester de MT5). El `sharpe` de arriba es por operacion.
    pub sharpe_anual: f64,
    /// Sortino anualizado (misma base que `sharpe_anual`).
    pub sortino_anual: f64,
    /// Costes totales de la corrida (R1.2): suma del desglose de sus
    /// operaciones. None en corridas antiguas sin desglose guardado.
    pub total_costs: Option<f64>,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            net_profit: 0.0, gross_profit: 0.0, profit_factor: 0.0, win_rate: 0.0,
            max_dd: 0.0, rdd: 0.0, sharpe: 0.0, sortino: 0.0, z_score: 0.0,
            r_squared: 0.0, n_trades: 0, avg_trade: 0.0, wfe: 0.0,
            mae_pct: 0.0, mfe_pct: 0.0,
            sharpe_anual: 0.0, sortino_anual: 0.0,
            total_costs: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BacktestOutput {
    pub metrics: Metrics,
    pub equity: Vec<f64>,   // muestras de equity (espaciadas)
    pub trades: Vec<Trade>,
}

impl Default for BacktestOutput {
    fn default() -> Self {
        Self { metrics: Metrics::default(), equity: vec![], trades: vec![] }
    }
}