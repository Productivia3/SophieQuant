//! engine/rule.rs — representación común de regla (H5, R3.1) y catálogo de
//! condiciones de entrada.
//!
//! Principio de diseño de Jesús (D5): espacio de exploración grande, pero
//! cada estrategia combina como máximo 3 condiciones de entrada, para
//! controlar el overfitting y no generar pocos trades. Stop loss, take
//! profit y trailing NO cuentan en ese máximo: protegen una operación ya
//! abierta, no deciden la entrada. La validación vive aquí, en un solo
//! sitio, y la usan igual el generador, el editor y el exportador.
//!
//! Una regla es: dirección (compra/venta) + 1..=3 condiciones del catálogo
//! + gestión de salida (SL/TP/trailing en múltiplos de ATR).
//!
//! Semántica de combinación (AND con estado): cada condición dice en cada
//! vela cerrada si está «activa» en el sentido de la estrategia y si en esa
//! vela ocurre su evento de entrada o de salida. Se entra cuando TODAS las
//! condiciones están activas y al menos una da su evento en esa vela; se
//! sale por señal cuando alguna da su evento de salida. Así un patrón de
//! vela puede combinarse con un filtro de tendencia (precio sobre su media)
//! sin exigir que el cruce y el patrón ocurran en la misma vela. Si en una
//! vela coinciden entrada y salida, manda la salida (conservador).
//!
//! Catálogo: 8 condiciones de indicadores (cruce de medias, precio frente a
//! EMA, precio frente a SMA, RSI, MACD, CCI, ruptura y volatilidad ATR) y
//! los 11 patrones de velas acordados. Un patrón alcista solo tiene sentido
//! en una estrategia de compra y uno bajista en una de venta (el doji vale
//! para ambas), así que por dirección hay 14 tipos de condición utilizables:
//! combinaciones de 1, 2 y 3 condiciones distintas = 14 + 91 + 364 = 469
//! formas de regla por dirección, 938 en total, antes de variar parámetros.
//! Con parámetros, el espacio es de millones de estrategias; cada una, eso
//! sí, con como mucho 3 ideas de entrada.
//!
//! Todo se evalúa sobre velas cerradas, sin mirar el futuro: la señal de la
//! vela i solo usa velas hasta i. El evaluador es incremental (vela a vela)
//! y es el mismo en barras y en ticks, para que no se desincronicen.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use super::rules::{Signal, Template};
use super::types::{Bar, Direction, EngineCfg};

/// Máximo de condiciones de entrada por estrategia (D5).
pub const MAX_ENTRY_CONDITIONS: usize = 3;

/// Los 11 patrones de velas del catálogo acordado (D5). No se amplía en H5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pattern {
    Doji,
    Hammer,
    ShootingStar,
    BullishEngulfing,
    BearishEngulfing,
    BullishHarami,
    BearishHarami,
    MorningStar,
    EveningStar,
    PiercingLine,
    DarkCloudCover,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternPolarity { Bullish, Bearish, Neutral }

impl Pattern {
    pub fn all() -> [Pattern; 11] {
        [
            Pattern::Doji, Pattern::Hammer, Pattern::ShootingStar,
            Pattern::BullishEngulfing, Pattern::BearishEngulfing,
            Pattern::BullishHarami, Pattern::BearishHarami,
            Pattern::MorningStar, Pattern::EveningStar,
            Pattern::PiercingLine, Pattern::DarkCloudCover,
        ]
    }

    pub fn polarity(&self) -> PatternPolarity {
        match self {
            Pattern::Doji => PatternPolarity::Neutral,
            Pattern::Hammer | Pattern::BullishEngulfing | Pattern::BullishHarami
            | Pattern::MorningStar | Pattern::PiercingLine => PatternPolarity::Bullish,
            Pattern::ShootingStar | Pattern::BearishEngulfing | Pattern::BearishHarami
            | Pattern::EveningStar | Pattern::DarkCloudCover => PatternPolarity::Bearish,
        }
    }

    /// Patrón contrario: su aparición cierra una posición abierta por el
    /// patrón original. El doji no tiene contrario (cierra SL/TP/trailing).
    pub fn opposite(&self) -> Option<Pattern> {
        match self {
            Pattern::Doji => None,
            Pattern::Hammer => Some(Pattern::ShootingStar),
            Pattern::ShootingStar => Some(Pattern::Hammer),
            Pattern::BullishEngulfing => Some(Pattern::BearishEngulfing),
            Pattern::BearishEngulfing => Some(Pattern::BullishEngulfing),
            Pattern::BullishHarami => Some(Pattern::BearishHarami),
            Pattern::BearishHarami => Some(Pattern::BullishHarami),
            Pattern::MorningStar => Some(Pattern::EveningStar),
            Pattern::EveningStar => Some(Pattern::MorningStar),
            Pattern::PiercingLine => Some(Pattern::DarkCloudCover),
            Pattern::DarkCloudCover => Some(Pattern::PiercingLine),
        }
    }

    pub fn key(&self) -> &'static str {
        match self {
            Pattern::Doji => "doji",
            Pattern::Hammer => "hammer",
            Pattern::ShootingStar => "shooting_star",
            Pattern::BullishEngulfing => "bullish_engulfing",
            Pattern::BearishEngulfing => "bearish_engulfing",
            Pattern::BullishHarami => "bullish_harami",
            Pattern::BearishHarami => "bearish_harami",
            Pattern::MorningStar => "morning_star",
            Pattern::EveningStar => "evening_star",
            Pattern::PiercingLine => "piercing_line",
            Pattern::DarkCloudCover => "dark_cloud_cover",
        }
    }

    pub fn label_es(&self) -> &'static str {
        match self {
            Pattern::Doji => "Doji",
            Pattern::Hammer => "Martillo",
            Pattern::ShootingStar => "Estrella fugaz",
            Pattern::BullishEngulfing => "Engulfing alcista",
            Pattern::BearishEngulfing => "Engulfing bajista",
            Pattern::BullishHarami => "Harami alcista",
            Pattern::BearishHarami => "Harami bajista",
            Pattern::MorningStar => "Morning star",
            Pattern::EveningStar => "Evening star",
            Pattern::PiercingLine => "Piercing line",
            Pattern::DarkCloudCover => "Dark cloud cover",
        }
    }

    pub fn description_es(&self) -> &'static str {
        match self {
            Pattern::Doji => "Vela de indecisión: abre y cierra casi al mismo precio.",
            Pattern::Hammer => "Mecha inferior larga: los vendedores empujaron y los compradores recuperaron el precio.",
            Pattern::ShootingStar => "Mecha superior larga: los compradores empujaron y los vendedores recuperaron el precio.",
            Pattern::BullishEngulfing => "Una vela alcista envuelve por completo el cuerpo de la vela bajista anterior.",
            Pattern::BearishEngulfing => "Una vela bajista envuelve por completo el cuerpo de la vela alcista anterior.",
            Pattern::BullishHarami => "Vela pequeña dentro del cuerpo de la vela bajista anterior: la caída se frena.",
            Pattern::BearishHarami => "Vela pequeña dentro del cuerpo de la vela alcista anterior: la subida se frena.",
            Pattern::MorningStar => "Tres velas: caída, pausa pequeña y recuperación alcista fuerte.",
            Pattern::EveningStar => "Tres velas: subida, pausa pequeña y caída bajista fuerte.",
            Pattern::PiercingLine => "Vela alcista que abre bajo el mínimo anterior y cierra por encima de la mitad de su cuerpo.",
            Pattern::DarkCloudCover => "Vela bajista que abre sobre el máximo anterior y cierra por debajo de la mitad de su cuerpo.",
        }
    }

    /// ¿Tiene sentido este patrón como condición de entrada en esa dirección?
    pub fn compatible(&self, dir: Direction) -> bool {
        match (self.polarity(), dir) {
            (PatternPolarity::Neutral, _) => true,
            (PatternPolarity::Bullish, Direction::Long) => true,
            (PatternPolarity::Bearish, Direction::Short) => true,
            _ => false,
        }
    }

    /// Detección sobre velas cerradas: `bars` termina en la vela a juzgar
    /// (la última) y puede traer las anteriores que el patrón necesite.
    /// Criterios OHLC explícitos y fijos, documentados en cada rama.
    pub fn detect(&self, bars: &[Bar]) -> bool {
        let Some(&c) = bars.last() else { return false };
        let body = (c.close - c.open).abs();
        let range = c.high - c.low;
        if range <= 0.0 { return false }
        let upper = c.high - c.open.max(c.close);
        let lower = c.open.min(c.close) - c.low;
        let prev = bars.get(bars.len().wrapping_sub(2));
        match self {
            // cuerpo ≤ 10 % del rango
            Pattern::Doji => body <= 0.10 * range,
            // cuerpo pequeño en el tercio superior, mecha inferior ≥ 2×cuerpo
            Pattern::Hammer => {
                body >= 0.05 * range
                    && lower >= 2.0 * body
                    && upper <= body
                    && c.open.min(c.close) >= c.low + 0.66 * range
            }
            // espejo del martillo
            Pattern::ShootingStar => {
                body >= 0.05 * range
                    && upper >= 2.0 * body
                    && lower <= body
                    && c.open.max(c.close) <= c.low + 0.34 * range
            }
            Pattern::BullishEngulfing => {
                let Some(p) = prev else { return false };
                let pbody = (p.close - p.open).abs();
                p.close < p.open && c.close > c.open
                    && c.open <= p.close && c.close >= p.open && body > pbody
            }
            Pattern::BearishEngulfing => {
                let Some(p) = prev else { return false };
                let pbody = (p.close - p.open).abs();
                p.close > p.open && c.close < c.open
                    && c.open >= p.close && c.close <= p.open && body > pbody
            }
            Pattern::BullishHarami => {
                let Some(p) = prev else { return false };
                let pbody = (p.close - p.open).abs();
                p.close < p.open && c.close >= c.open && body < pbody
                    && c.open.max(c.close) <= p.open && c.open.min(c.close) >= p.close
            }
            Pattern::BearishHarami => {
                let Some(p) = prev else { return false };
                let pbody = (p.close - p.open).abs();
                p.close > p.open && c.close <= c.open && body < pbody
                    && c.open.max(c.close) <= p.close && c.open.min(c.close) >= p.open
            }
            Pattern::MorningStar => {
                if bars.len() < 3 { return false }
                let (a, b) = (bars[bars.len() - 3], bars[bars.len() - 2]);
                let abody = (a.close - a.open).abs();
                let bbody = (b.close - b.open).abs();
                a.close < a.open && abody >= 0.5 * (a.high - a.low)
                    && bbody <= 0.3 * abody
                    && b.open.max(b.close) <= a.close
                    && c.close > c.open
                    && c.close >= (a.open + a.close) / 2.0
            }
            Pattern::EveningStar => {
                if bars.len() < 3 { return false }
                let (a, b) = (bars[bars.len() - 3], bars[bars.len() - 2]);
                let abody = (a.close - a.open).abs();
                let bbody = (b.close - b.open).abs();
                a.close > a.open && abody >= 0.5 * (a.high - a.low)
                    && bbody <= 0.3 * abody
                    && b.open.min(b.close) >= a.close
                    && c.close < c.open
                    && c.close <= (a.open + a.close) / 2.0
            }
            Pattern::PiercingLine => {
                let Some(p) = prev else { return false };
                p.close < p.open && c.close > c.open
                    && c.open < p.low
                    && c.close > (p.open + p.close) / 2.0
                    && c.close < p.open
            }
            Pattern::DarkCloudCover => {
                let Some(p) = prev else { return false };
                p.close > p.open && c.close < c.open
                    && c.open > p.high
                    && c.close < (p.open + p.close) / 2.0
                    && c.close > p.open
            }
        }
    }
}

/// Una condición de entrada del catálogo, con sus parámetros acotados.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Condition {
    /// Cruce de EMA rápida sobre SMA lenta (plantilla histórica).
    MaCross { fast: u32, slow: u32 },
    /// Precio frente a su EMA: filtro de tendencia.
    PriceVsEma { period: u32 },
    /// Precio frente a su SMA: filtro de tendencia.
    PriceVsSma { period: u32 },
    /// Reversión RSI: compra al salir de sobreventa, vende al salir de
    /// sobrecompra (plantilla histórica).
    RsiReversion { period: u32, low: f64, high: f64 },
    /// Cruce de la línea MACD sobre su señal.
    MacdCross { fast: u32, slow: u32, signal: u32 },
    /// Reversión CCI: compra cuando el CCI recupera el nivel bajo.
    CciReversion { period: u32, low: f64, high: f64 },
    /// Ruptura del máximo/mínimo de la ventana de cierres (plantilla histórica).
    Breakout { lookback: u32 },
    /// Volatilidad suficiente: ATR por encima de su propia media.
    AtrVolatility { period: u32, lookback: u32 },
    /// Patrón de velas del catálogo de 11.
    Pattern { pattern: Pattern },
}

impl Condition {
    /// Clave de tipo de condición (los patrones comparten «pattern»).
    pub fn kind_key(&self) -> &'static str {
        match self {
            Condition::MaCross { .. } => "ma_cross",
            Condition::PriceVsEma { .. } => "price_vs_ema",
            Condition::PriceVsSma { .. } => "price_vs_sma",
            Condition::RsiReversion { .. } => "rsi_reversion",
            Condition::MacdCross { .. } => "macd_cross",
            Condition::CciReversion { .. } => "cci_reversion",
            Condition::Breakout { .. } => "breakout",
            Condition::AtrVolatility { .. } => "atr_volatility",
            Condition::Pattern { .. } => "pattern",
        }
    }

    /// Identidad para detectar repetidas: dos patrones distintos sí pueden
    /// combinarse; el mismo patrón dos veces, no.
    pub fn identity_key(&self) -> String {
        match self {
            Condition::Pattern { pattern } => format!("pattern:{}", pattern.key()),
            _ => self.kind_key().to_string(),
        }
    }

    pub fn label_es(&self) -> String {
        match self {
            Condition::MaCross { fast, slow } => format!("Cruce de medias {fast}/{slow}"),
            Condition::PriceVsEma { period } => format!("Precio frente a EMA {period}"),
            Condition::PriceVsSma { period } => format!("Precio frente a SMA {period}"),
            Condition::RsiReversion { period, low, high } =>
                format!("RSI {period} ({low:.0}/{high:.0})"),
            Condition::MacdCross { fast, slow, signal } =>
                format!("MACD {fast}/{slow}/{signal}"),
            Condition::CciReversion { period, low, high } =>
                format!("CCI {period} ({low:.0}/{high:.0})"),
            Condition::Breakout { lookback } => format!("Ruptura de {lookback} velas"),
            Condition::AtrVolatility { period, lookback } =>
                format!("Volatilidad ATR {period} sobre su media de {lookback}"),
            Condition::Pattern { pattern } => pattern.label_es().to_string(),
        }
    }

    pub fn description_es(&self) -> String {
        match self {
            Condition::MaCross { .. } =>
                "Entra cuando la media rápida cruza a la lenta en el sentido de la estrategia.".into(),
            Condition::PriceVsEma { .. } | Condition::PriceVsSma { .. } =>
                "Filtro de tendencia: el precio está del lado correcto de su media.".into(),
            Condition::RsiReversion { .. } =>
                "Entra cuando el RSI sale de la zona extrema contraria a la estrategia.".into(),
            Condition::MacdCross { .. } =>
                "Entra cuando la línea MACD cruza a su señal en el sentido de la estrategia.".into(),
            Condition::CciReversion { .. } =>
                "Entra cuando el CCI recupera el nivel extremo contrario a la estrategia.".into(),
            Condition::Breakout { .. } =>
                "Entra cuando el cierre rompe el extremo de la ventana en el sentido de la estrategia.".into(),
            Condition::AtrVolatility { .. } =>
                "Filtro de volatilidad: el ATR está por encima de su media reciente.".into(),
            Condition::Pattern { pattern } => pattern.description_es().to_string(),
        }
    }

    /// Parámetros numéricos en orden estable (para mutar/perturbar y para el
    /// editor). Los patrones no tienen parámetros: criterios fijos.
    pub fn numeric_params(&self) -> Vec<f64> {
        match self {
            Condition::MaCross { fast, slow } => vec![*fast as f64, *slow as f64],
            Condition::PriceVsEma { period } | Condition::PriceVsSma { period } =>
                vec![*period as f64],
            Condition::RsiReversion { period, low, high } =>
                vec![*period as f64, *low, *high],
            Condition::MacdCross { fast, slow, signal } =>
                vec![*fast as f64, *slow as f64, *signal as f64],
            Condition::CciReversion { period, low, high } =>
                vec![*period as f64, *low, *high],
            Condition::Breakout { lookback } => vec![*lookback as f64],
            Condition::AtrVolatility { period, lookback } =>
                vec![*period as f64, *lookback as f64],
            Condition::Pattern { .. } => vec![],
        }
    }

    /// Misma condición con otros parámetros numéricos (se validan después).
    pub fn with_numeric_params(&self, p: &[f64]) -> Condition {
        let u = |i: usize, d: u32| p.get(i).map(|v| v.round().max(0.0) as u32).unwrap_or(d);
        let f = |i: usize, d: f64| p.get(i).copied().unwrap_or(d);
        match self {
            Condition::MaCross { fast, slow } =>
                Condition::MaCross { fast: u(0, *fast), slow: u(1, *slow) },
            Condition::PriceVsEma { period } => Condition::PriceVsEma { period: u(0, *period) },
            Condition::PriceVsSma { period } => Condition::PriceVsSma { period: u(0, *period) },
            Condition::RsiReversion { period, low, high } =>
                Condition::RsiReversion { period: u(0, *period), low: f(1, *low), high: f(2, *high) },
            Condition::MacdCross { fast, slow, signal } =>
                Condition::MacdCross { fast: u(0, *fast), slow: u(1, *slow), signal: u(2, *signal) },
            Condition::CciReversion { period, low, high } =>
                Condition::CciReversion { period: u(0, *period), low: f(1, *low), high: f(2, *high) },
            Condition::Breakout { lookback } => Condition::Breakout { lookback: u(0, *lookback) },
            Condition::AtrVolatility { period, lookback } =>
                Condition::AtrVolatility { period: u(0, *period), lookback: u(1, *lookback) },
            Condition::Pattern { .. } => self.clone(),
        }
    }

    fn validate_params(&self) -> Result<(), String> {
        let periodo = |nombre: &str, v: u32, min: u32, max: u32| -> Result<(), String> {
            if v < min || v > max {
                Err(format!("«{}»: {nombre} debe estar entre {min} y {max} (vale {v})", self.label_es()))
            } else { Ok(()) }
        };
        match self {
            Condition::MaCross { fast, slow } => {
                periodo("la media rápida", *fast, 2, 400)?;
                periodo("la media lenta", *slow, 3, 400)?;
                if fast >= slow {
                    return Err(format!("«{}»: la media rápida debe ser menor que la lenta", self.label_es()));
                }
            }
            Condition::PriceVsEma { period } | Condition::PriceVsSma { period } =>
                periodo("el periodo", *period, 2, 400)?,
            Condition::RsiReversion { period, low, high } => {
                periodo("el periodo RSI", *period, 2, 100)?;
                if !(0.0 < *low && *low < *high && *high < 100.0) {
                    return Err(format!("«{}»: los umbrales deben cumplir 0 < bajo < alto < 100", self.label_es()));
                }
            }
            Condition::MacdCross { fast, slow, signal } => {
                periodo("la EMA rápida", *fast, 2, 100)?;
                periodo("la EMA lenta", *slow, 3, 200)?;
                periodo("la señal", *signal, 2, 100)?;
                if fast >= slow {
                    return Err(format!("«{}»: la EMA rápida debe ser menor que la lenta", self.label_es()));
                }
            }
            Condition::CciReversion { period, low, high } => {
                periodo("el periodo CCI", *period, 5, 100)?;
                if !(-300.0 <= *low && *low < *high && *high <= 300.0) {
                    return Err(format!("«{}»: los niveles deben cumplir −300 ≤ bajo < alto ≤ 300", self.label_es()));
                }
            }
            Condition::Breakout { lookback } => periodo("la ventana", *lookback, 5, 200)?,
            Condition::AtrVolatility { period, lookback } => {
                periodo("el periodo ATR", *period, 5, 100)?;
                periodo("la ventana de la media", *lookback, 5, 200)?;
            }
            Condition::Pattern { .. } => {}
        }
        Ok(())
    }
}

/// Gestión de salida: no cuenta en el máximo de 3 condiciones (D5).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExitManagement {
    pub sl_atr_mult: f64,
    pub tp_atr_mult: f64,
    pub trailing_atr_mult: f64,
}

impl Default for ExitManagement {
    fn default() -> Self {
        Self { sl_atr_mult: 2.0, tp_atr_mult: 3.0, trailing_atr_mult: 0.0 }
    }
}

/// La regla común: dirección + 1..=3 condiciones de entrada + salida.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub direction: Direction,
    pub conditions: Vec<Condition>,
    #[serde(default)]
    pub exit: ExitManagement,
}

impl Rule {
    pub fn new(direction: Direction, conditions: Vec<Condition>) -> Result<Rule, String> {
        let rule = Rule { direction, conditions, exit: ExitManagement::default() };
        rule.validate()?;
        Ok(rule)
    }

    /// Validación única de la regla (D5): la usan generador, editor,
    /// backtest y exportador. Errores en español sencillo.
    pub fn validate(&self) -> Result<(), String> {
        if self.conditions.is_empty() {
            return Err("la estrategia necesita al menos 1 condición de entrada".into());
        }
        if self.conditions.len() > MAX_ENTRY_CONDITIONS {
            return Err(format!(
                "máximo {MAX_ENTRY_CONDITIONS} condiciones de entrada por estrategia \
                 (esta tiene {}): más condiciones encajan el pasado y generan pocas \
                 operaciones; quita alguna",
                self.conditions.len()
            ));
        }
        for (i, c) in self.conditions.iter().enumerate() {
            c.validate_params()?;
            if self.conditions[..i].iter().any(|o| o.identity_key() == c.identity_key()) {
                return Err(format!(
                    "la condición «{}» está repetida: cada tipo de condición solo puede usarse una vez",
                    c.label_es()
                ));
            }
            if let Condition::Pattern { pattern } = c {
                if !pattern.compatible(self.direction) {
                    return Err(format!(
                        "el patrón «{}» no tiene sentido en una estrategia de {}",
                        pattern.label_es(),
                        self.direction.label_es().to_lowercase()
                    ));
                }
            }
        }
        let e = &self.exit;
        if !(e.sl_atr_mult > 0.0 && e.sl_atr_mult <= 20.0)
            || !(0.0 <= e.tp_atr_mult && e.tp_atr_mult <= 20.0)
            || !(0.0 <= e.trailing_atr_mult && e.trailing_atr_mult <= 20.0)
        {
            return Err("stop, objetivo y trailing deben estar entre 0 y 20 × ATR (el stop, mayor que 0)".into());
        }
        Ok(())
    }

    /// Conversión de las plantillas históricas: una sola condición, mismas
    /// señales y mismos resultados que antes de H5. Los parámetros p2/p3 de
    /// la ruptura eran etiquetas de SL/TP que el motor en barras no aplicaba
    /// (mandaba la configuración), así que la salida queda en los valores
    /// por defecto históricos (2/3/0 × ATR).
    pub fn from_template(tmpl: Template, p: [f64; 3], dir: Direction) -> Rule {
        let cond = match tmpl {
            Template::MaCross => Condition::MaCross {
                fast: p[0].max(2.0) as u32,
                slow: p[1].max(3.0) as u32,
            },
            Template::RsiReversion => Condition::RsiReversion {
                period: p[0].max(2.0) as u32, low: p[1], high: p[2],
            },
            Template::AtrBreakout => Condition::Breakout { lookback: p[0].max(5.0) as u32 },
        };
        Rule { direction: dir, conditions: vec![cond], exit: ExitManagement::default() }
    }

    /// Si la regla es exactamente una plantilla histórica, su (plantilla,
    /// parámetros) para compatibilidad con lo guardado antes de H5.
    pub fn as_template(&self) -> Option<(Template, [f64; 3])> {
        if self.conditions.len() != 1 { return None }
        match self.conditions[0] {
            Condition::MaCross { fast, slow } =>
                Some((Template::MaCross, [fast as f64, slow as f64, 0.0])),
            Condition::RsiReversion { period, low, high } =>
                Some((Template::RsiReversion, [period as f64, low, high])),
            Condition::Breakout { lookback } =>
                Some((Template::AtrBreakout, [lookback as f64, 2.0, 3.0])),
            _ => None,
        }
    }

    /// Nombre sencillo que resume condiciones y dirección.
    pub fn summary_name(&self) -> String {
        let partes: Vec<String> = self.conditions.iter().map(|c| c.label_es()).collect();
        format!("{} · {}", partes.join(" + "), self.direction.label_es())
    }

    /// Catálogo utilizable en una dirección, con parámetros por defecto:
    /// 8 indicadores + patrones compatibles (6 de 11, doji incluido).
    pub fn catalog(dir: Direction) -> Vec<Condition> {
        let mut out = vec![
            Condition::MaCross { fast: 20, slow: 50 },
            Condition::PriceVsEma { period: 50 },
            Condition::PriceVsSma { period: 50 },
            Condition::RsiReversion { period: 14, low: 30.0, high: 70.0 },
            Condition::MacdCross { fast: 12, slow: 26, signal: 9 },
            Condition::CciReversion { period: 14, low: -100.0, high: 100.0 },
            Condition::Breakout { lookback: 20 },
            Condition::AtrVolatility { period: 14, lookback: 50 },
        ];
        for pattern in Pattern::all() {
            if pattern.compatible(dir) {
                out.push(Condition::Pattern { pattern });
            }
        }
        out
    }

    /// Formas de regla (sin contar parámetros) que permite el catálogo:
    /// combinaciones de 1 a 3 tipos distintos por dirección, por 2.
    #[cfg(test)]
    pub fn exploration_shapes() -> usize {
        let n = Rule::catalog(Direction::Long).len();
        let comb = |n: usize, k: usize| -> usize {
            let mut num = 1usize;
            let mut den = 1usize;
            for i in 0..k { num *= n - i; den *= i + 1; }
            num / den
        };
        2 * (comb(n, 1) + comb(n, 2) + comb(n, 3))
    }

    /// JSON para guardar en `strategies.logic` / `params`.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "rule": self })
    }

    /// Lee la regla guardada; si no hay (estrategia anterior a H5), convierte
    /// la plantilla + parámetros históricos. Una regla guardada inválida es
    /// un error claro, no se sustituye en silencio.
    pub fn from_saved(
        logic_json: Option<&str>,
        params_json: Option<&str>,
        template_id: Option<i64>,
        direction: Direction,
        cfg: Option<&EngineCfg>,
    ) -> Result<Rule, String> {
        for raw in [logic_json, params_json].into_iter().flatten() {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) {
                if let Some(r) = v.get("rule") {
                    let rule: Rule = serde_json::from_value(r.clone())
                        .map_err(|e| format!("regla guardada no legible: {e}"))?;
                    rule.validate()?;
                    return Ok(rule);
                }
            }
        }
        let tmpl = Template::from_id(template_id.unwrap_or(1)).unwrap_or(Template::MaCross);
        let params: [f64; 3] = params_json
            .and_then(|j| serde_json::from_str::<serde_json::Value>(j).ok())
            .and_then(|v| v.get("p").and_then(|x| serde_json::from_value::<Vec<f64>>(x.clone()).ok()))
            .and_then(|v| <[f64; 3]>::try_from(v).ok())
            .unwrap_or_else(|| tmpl.default_params());
        let mut rule = Rule::from_template(tmpl, params, direction);
        // estrategia antigua: su gestión de salida era la configuración
        // global vigente, no los valores por defecto de la regla nueva
        if let Some(cfg) = cfg {
            rule.exit = ExitManagement {
                sl_atr_mult: cfg.sl_atr_mult,
                tp_atr_mult: cfg.tp_atr_mult,
                trailing_atr_mult: cfg.trailing_atr_mult,
            };
        }
        Ok(rule)
    }
}

// ── Evaluación incremental ────────────────────────────────────────────

/// Lo que una condición dice en una vela, en orientación de compra; la
/// venta es el espejo (entra donde la compra sale y viceversa).
#[derive(Debug, Clone, Copy, Default)]
struct CondOut {
    active_long: bool,
    active_short: bool,
    enter_long: bool,
    exit_long: bool,
    enter_short: bool,
    exit_short: bool,
}

impl CondOut {
    /// Condición espejo: la venta entra donde la compra sale y viceversa.
    fn espejo(active_long: bool, active_short: bool, enter_long: bool, exit_long: bool) -> Self {
        Self {
            active_long, active_short, enter_long, exit_long,
            enter_short: exit_long, exit_short: enter_long,
        }
    }
}

struct EmaState { period: usize, seed_sum: f64, value: f64, prev: f64, n: usize }
impl EmaState {
    fn new(period: u32) -> Self {
        Self { period: period.max(1) as usize, seed_sum: 0.0, value: f64::NAN, prev: f64::NAN, n: 0 }
    }
    fn push(&mut self, v: f64) -> f64 {
        self.prev = self.value;
        self.n += 1;
        if self.n < self.period {
            self.seed_sum += v;
            self.value = f64::NAN;
        } else if self.n == self.period {
            self.seed_sum += v;
            self.value = self.seed_sum / self.period as f64;
        } else {
            let k = 2.0 / (self.period as f64 + 1.0);
            self.value = v * k + self.value * (1.0 - k);
        }
        self.value
    }
}

struct SmaState { period: usize, window: VecDeque<f64>, sum: f64, prev: f64 }
impl SmaState {
    fn new(period: u32) -> Self {
        Self { period: period.max(1) as usize, window: VecDeque::new(), sum: 0.0, prev: f64::NAN }
    }
    fn push(&mut self, v: f64) -> f64 {
        self.prev = if self.window.len() == self.period {
            self.sum / self.period as f64
        } else { f64::NAN };
        self.window.push_back(v);
        self.sum += v;
        if self.window.len() > self.period {
            self.sum -= self.window.pop_front().unwrap();
        }
        if self.window.len() == self.period {
            self.sum / self.period as f64
        } else { f64::NAN }
    }
}

struct RsiState {
    period: usize, n: usize, prev_close: f64,
    seed_gain: f64, seed_loss: f64, avg_gain: f64, avg_loss: f64, prev: f64,
}
impl RsiState {
    fn new(period: u32) -> Self {
        Self {
            period: period.max(1) as usize, n: 0, prev_close: f64::NAN,
            seed_gain: 0.0, seed_loss: 0.0, avg_gain: 0.0, avg_loss: 0.0, prev: f64::NAN,
        }
    }
    fn push(&mut self, close: f64) -> f64 {
        let i = self.n;
        self.n += 1;
        if i == 0 {
            self.prev_close = close;
            self.prev = f64::NAN;
            return f64::NAN;
        }
        let d = close - self.prev_close;
        self.prev_close = close;
        let value = if i <= self.period {
            if d > 0.0 { self.seed_gain += d } else { self.seed_loss -= d }
            if i == self.period {
                self.avg_gain = self.seed_gain / self.period as f64;
                self.avg_loss = self.seed_loss / self.period as f64;
                rsi_value(self.avg_gain, self.avg_loss)
            } else { f64::NAN }
        } else {
            let p = self.period as f64;
            self.avg_gain = (self.avg_gain * (p - 1.0) + d.max(0.0)) / p;
            self.avg_loss = (self.avg_loss * (p - 1.0) + (-d).max(0.0)) / p;
            rsi_value(self.avg_gain, self.avg_loss)
        };
        self.prev = if i == 0 { f64::NAN } else { self.prev };
        value
    }
}

fn rsi_value(avg_gain: f64, avg_loss: f64) -> f64 {
    100.0 - 100.0 / (1.0 + if avg_loss == 0.0 { f64::INFINITY } else { avg_gain / avg_loss })
}

enum CondState {
    MaCross { fast: EmaState, slow: SmaState },
    PriceVsEma { ema: EmaState, prev_close: f64 },
    PriceVsSma { sma: SmaState, prev_close: f64 },
    Rsi { rsi: RsiState, low: f64, high: f64, prev: f64 },
    Macd { fast: EmaState, slow: EmaState, signal: EmaState, prev_line: f64, prev_signal: f64 },
    Cci { period: usize, window: VecDeque<f64>, low: f64, high: f64, prev: f64 },
    Breakout { lookback: usize, closes: VecDeque<f64> },
    AtrVolatility { atr: AtrState, avg: SmaState, prev_atr: f64, prev_avg: f64 },
    Pattern { pattern: Pattern },
}

struct AtrState { period: usize, n: usize, seed_sum: f64, value: f64, prev_bar: Option<Bar> }
impl AtrState {
    fn new(period: u32) -> Self {
        Self { period: period.max(1) as usize, n: 0, seed_sum: 0.0, value: f64::NAN, prev_bar: None }
    }
    fn push(&mut self, bar: &Bar) -> f64 {
        let i = self.n;
        self.n += 1;
        if let Some(prev) = self.prev_bar {
            let tr = (bar.high - bar.low)
                .max((bar.high - prev.close).abs())
                .max((bar.low - prev.close).abs());
            if i <= self.period {
                self.seed_sum += tr;
                if i == self.period {
                    self.value = self.seed_sum / self.period as f64;
                }
            } else {
                self.value = (self.value * (self.period as f64 - 1.0) + tr) / self.period as f64;
            }
        }
        self.prev_bar = Some(*bar);
        self.value
    }
}

impl CondState {
    fn new(cond: &Condition) -> Self {
        match cond {
            Condition::MaCross { fast, slow } =>
                CondState::MaCross { fast: EmaState::new(*fast), slow: SmaState::new(*slow) },
            Condition::PriceVsEma { period } =>
                CondState::PriceVsEma { ema: EmaState::new(*period), prev_close: f64::NAN },
            Condition::PriceVsSma { period } =>
                CondState::PriceVsSma { sma: SmaState::new(*period), prev_close: f64::NAN },
            Condition::RsiReversion { period, low, high } =>
                CondState::Rsi { rsi: RsiState::new(*period), low: *low, high: *high, prev: f64::NAN },
            Condition::MacdCross { fast, slow, signal } => CondState::Macd {
                fast: EmaState::new(*fast), slow: EmaState::new(*slow),
                signal: EmaState::new(*signal), prev_line: f64::NAN, prev_signal: f64::NAN,
            },
            Condition::CciReversion { period, low, high } => CondState::Cci {
                period: *period as usize, window: VecDeque::new(),
                low: *low, high: *high, prev: f64::NAN,
            },
            Condition::Breakout { lookback } =>
                CondState::Breakout { lookback: *lookback as usize, closes: VecDeque::new() },
            Condition::AtrVolatility { period, lookback } => CondState::AtrVolatility {
                atr: AtrState::new(*period), avg: SmaState::new(*lookback),
                prev_atr: f64::NAN, prev_avg: f64::NAN,
            },
            Condition::Pattern { pattern } => CondState::Pattern { pattern: *pattern },
        }
    }

    fn push(&mut self, bar: &Bar, ultimas: &[Bar]) -> CondOut {
        match self {
            CondState::MaCross { fast, slow } => {
                let f = fast.push(bar.close);
                let s = slow.push(bar.close);
                CondOut::espejo(
                    !f.is_nan() && !s.is_nan() && f > s,
                    !f.is_nan() && !s.is_nan() && f < s,
                    !fast.prev.is_nan() && !slow.prev.is_nan()
                        && fast.prev <= slow.prev && f > s,
                    !fast.prev.is_nan() && !slow.prev.is_nan()
                        && fast.prev >= slow.prev && f < s,
                )
            }
            CondState::PriceVsEma { ema, prev_close } => {
                let ma = ema.push(bar.close);
                let out = CondOut::espejo(
                    !ma.is_nan() && bar.close > ma,
                    !ma.is_nan() && bar.close < ma,
                    !ema.prev.is_nan() && !prev_close.is_nan()
                        && *prev_close <= ema.prev && bar.close > ma,
                    !ema.prev.is_nan() && !prev_close.is_nan()
                        && *prev_close >= ema.prev && bar.close < ma,
                );
                *prev_close = bar.close;
                out
            }
            CondState::PriceVsSma { sma, prev_close } => {
                let ma = sma.push(bar.close);
                let out = CondOut::espejo(
                    !ma.is_nan() && bar.close > ma,
                    !ma.is_nan() && bar.close < ma,
                    !sma.prev.is_nan() && !prev_close.is_nan()
                        && *prev_close <= sma.prev && bar.close > ma,
                    !sma.prev.is_nan() && !prev_close.is_nan()
                        && *prev_close >= sma.prev && bar.close < ma,
                );
                *prev_close = bar.close;
                out
            }
            CondState::Rsi { rsi, low, high, prev } => {
                let v = rsi.push(bar.close);
                let out = CondOut::espejo(
                    !v.is_nan() && v < *low,
                    !v.is_nan() && v > *high,
                    !prev.is_nan() && !v.is_nan() && *prev >= *low && v < *low,
                    !prev.is_nan() && !v.is_nan() && *prev <= *high && v > *high,
                );
                *prev = v;
                out
            }
            CondState::Macd { fast, slow, signal, prev_line, prev_signal } => {
                let f = fast.push(bar.close);
                let s = slow.push(bar.close);
                let line = if f.is_nan() || s.is_nan() { f64::NAN } else { f - s };
                let sig = if line.is_nan() { f64::NAN } else { signal.push(line) };
                let out = CondOut::espejo(
                    !line.is_nan() && !sig.is_nan() && line > sig,
                    !line.is_nan() && !sig.is_nan() && line < sig,
                    !prev_line.is_nan() && !prev_signal.is_nan()
                        && *prev_line <= *prev_signal && line > sig,
                    !prev_line.is_nan() && !prev_signal.is_nan()
                        && *prev_line >= *prev_signal && line < sig,
                );
                *prev_line = line;
                *prev_signal = sig;
                out
            }
            CondState::Cci { period, window, low, high, prev } => {
                let tipico = (bar.high + bar.low + bar.close) / 3.0;
                window.push_back(tipico);
                if window.len() > *period { window.pop_front(); }
                let v = if window.len() == *period {
                    let media = window.iter().sum::<f64>() / *period as f64;
                    let desv = window.iter().map(|x| (x - media).abs()).sum::<f64>()
                        / *period as f64;
                    if desv > 0.0 { (tipico - media) / (0.015 * desv) } else { f64::NAN }
                } else { f64::NAN };
                let out = CondOut::espejo(
                    !v.is_nan() && v > *low,
                    !v.is_nan() && v < *high,
                    !prev.is_nan() && !v.is_nan() && *prev <= *low && v > *low,
                    !prev.is_nan() && !v.is_nan() && *prev >= *high && v < *high,
                );
                *prev = v;
                out
            }
            CondState::Breakout { lookback, closes } => {
                // ventana de cierres anteriores a esta vela, como la plantilla
                let out = if closes.len() >= *lookback {
                    let ventana: Vec<f64> = closes.iter().rev().take(*lookback).copied().collect();
                    let hh = ventana.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    let ll = ventana.iter().copied().fold(f64::INFINITY, f64::min);
                    CondOut::espejo(
                        bar.close >= ll,
                        bar.close <= hh,
                        bar.close > hh,
                        bar.close < ll,
                    )
                } else {
                    CondOut::default()
                };
                closes.push_back(bar.close);
                while closes.len() > *lookback { closes.pop_front(); }
                out
            }
            CondState::AtrVolatility { atr, avg, prev_atr, prev_avg } => {
                let a = atr.push(bar);
                let m = if a.is_nan() { f64::NAN } else { avg.push(a) };
                let activa = !a.is_nan() && !m.is_nan() && a > m;
                let out = CondOut::espejo(
                    activa,
                    activa,
                    !prev_atr.is_nan() && !prev_avg.is_nan()
                        && *prev_atr <= *prev_avg && activa,
                    !prev_atr.is_nan() && !prev_avg.is_nan()
                        && *prev_atr >= *prev_avg && !a.is_nan() && !m.is_nan() && a < m,
                );
                *prev_atr = a;
                *prev_avg = m;
                out
            }
            CondState::Pattern { pattern } => {
                // orientación compra: entra el patrón alcista (o doji) y sale
                // el bajista contrario; en una regla de venta el patrón es
                // bajista y el espejo hace el resto.
                let (alcista, bajista) = match pattern.polarity() {
                    PatternPolarity::Bullish =>
                        (pattern.detect(ultimas),
                         pattern.opposite().map(|p| p.detect(ultimas)).unwrap_or(false)),
                    PatternPolarity::Bearish =>
                        (pattern.opposite().map(|p| p.detect(ultimas)).unwrap_or(false),
                         pattern.detect(ultimas)),
                    PatternPolarity::Neutral => {
                        let d = pattern.detect(ultimas);
                        (d, d)
                    }
                };
                // el doji entra en ambas direcciones y no da salida propia
                let neutro = pattern.polarity() == PatternPolarity::Neutral;
                CondOut {
                    active_long: alcista,
                    active_short: bajista,
                    enter_long: alcista,
                    exit_long: bajista && !neutro,
                    enter_short: bajista,
                    exit_short: alcista && !neutro,
                }
            }
        }
    }
}

/// Evaluador incremental de una regla: vela cerrada a vela cerrada.
/// Es el mismo en barras y en ticks. También da el ATR(14) vigente para
/// stop/objetivo/trailing, como hacía el motor de ticks.
pub struct RuleEvaluator {
    rule: Rule,
    states: Vec<CondState>,
    ultimas: VecDeque<Bar>,
    atr: AtrState,
}

impl RuleEvaluator {
    pub fn new(rule: Rule) -> Result<Self, String> {
        rule.validate()?;
        let states = rule.conditions.iter().map(CondState::new).collect();
        Ok(Self { rule, states, ultimas: VecDeque::new(), atr: AtrState::new(14) })
    }

    /// Alimenta una vela cerrada y devuelve (señal de esa vela, ATR vigente).
    /// Solo usa velas hasta esta: sin mirar el futuro.
    pub fn push(&mut self, bar: &Bar) -> (Signal, f64) {
        self.ultimas.push_back(*bar);
        while self.ultimas.len() > 3 { self.ultimas.pop_front(); }
        let ultimas: Vec<Bar> = self.ultimas.iter().copied().collect();
        let outs: Vec<CondOut> = self.states.iter_mut()
            .map(|s| s.push(bar, &ultimas))
            .collect();
        let atr = self.atr.push(bar);
        let signal = match self.rule.direction {
            Direction::Long => {
                if outs.iter().any(|o| o.exit_long) {
                    Signal::ExitLong
                } else if outs.iter().all(|o| o.active_long)
                    && outs.iter().any(|o| o.enter_long)
                {
                    Signal::EnterLong
                } else {
                    Signal::None
                }
            }
            Direction::Short => {
                if outs.iter().any(|o| o.exit_short) {
                    Signal::ExitShort
                } else if outs.iter().all(|o| o.active_short)
                    && outs.iter().any(|o| o.enter_short)
                {
                    Signal::EnterShort
                } else {
                    Signal::None
                }
            }
        };
        (signal, atr)
    }
}

/// Señales de una regla sobre la serie completa de velas (mismo evaluador
/// incremental que en ticks, alimentado vela a vela).
pub fn evaluate_rule(rule: &Rule, bars: &[Bar]) -> Result<Vec<Signal>, String> {
    let mut ev = RuleEvaluator::new(rule.clone())?;
    Ok(bars.iter().map(|b| ev.push(b).0).collect())
}

// ── tests de la regla común ───────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::backtest;
    use crate::engine::rules::evaluate_dir;

    fn bar(o: f64, h: f64, l: f64, c: f64) -> Bar {
        Bar { time: 0, open: o, high: h, low: l, close: c, volume: 100.0 }
    }

    #[test]
    fn validacion_maximo_3_y_errores_claros() {
        // 4 condiciones: rechazado con el motivo en sencillo
        let cuatro = Rule {
            direction: Direction::Long,
            conditions: vec![
                Condition::MaCross { fast: 5, slow: 20 },
                Condition::PriceVsEma { period: 50 },
                Condition::RsiReversion { period: 14, low: 30.0, high: 70.0 },
                Condition::Pattern { pattern: Pattern::Hammer },
            ],
            exit: ExitManagement::default(),
        };
        let err = cuatro.validate().unwrap_err();
        assert!(err.contains("máximo 3 condiciones"), "{err}");
        assert!(evaluate_rule(&cuatro, &[]).is_err(), "el núcleo rechaza >3");
        // 0 condiciones
        assert!(Rule::new(Direction::Long, vec![]).is_err());
        // repetida del mismo tipo
        let repetida = Rule::new(Direction::Long, vec![
            Condition::PriceVsEma { period: 20 },
            Condition::PriceVsEma { period: 50 },
        ]);
        assert!(repetida.unwrap_err().contains("repetida"));
        // dos patrones distintos sí combinan; el mismo dos veces, no
        assert!(Rule::new(Direction::Long, vec![
            Condition::Pattern { pattern: Pattern::Hammer },
            Condition::Pattern { pattern: Pattern::Doji },
        ]).is_ok());
        assert!(Rule::new(Direction::Long, vec![
            Condition::Pattern { pattern: Pattern::Hammer },
            Condition::Pattern { pattern: Pattern::Hammer },
        ]).is_err());
        // parámetros fuera de rango
        assert!(Rule::new(Direction::Long, vec![
            Condition::MaCross { fast: 50, slow: 20 }]).is_err());
        assert!(Rule::new(Direction::Long, vec![
            Condition::RsiReversion { period: 14, low: 70.0, high: 30.0 }]).is_err());
        // patrón alcista en estrategia de venta
        let err = Rule::new(Direction::Short, vec![
            Condition::Pattern { pattern: Pattern::Hammer }]).unwrap_err();
        assert!(err.contains("no tiene sentido"), "{err}");
        // 3 válidas pasan; SL/TP/trailing no cuentan en el máximo
        let ok = Rule::new(Direction::Long, vec![
            Condition::MaCross { fast: 5, slow: 20 },
            Condition::PriceVsEma { period: 50 },
            Condition::Pattern { pattern: Pattern::Hammer },
        ]).unwrap();
        assert_eq!(ok.conditions.len(), 3);
    }

    #[test]
    fn catalogo_y_espacio_de_exploracion() {
        // 8 indicadores + 6 patrones compatibles por dirección = 14 tipos;
        // combinaciones de 1..3 = 469 por dirección, 938 formas en total
        assert_eq!(Rule::catalog(Direction::Long).len(), 14);
        assert_eq!(Rule::catalog(Direction::Short).len(), 14);
        assert_eq!(Rule::exploration_shapes(), 938);
        assert_eq!(Pattern::all().len(), 11);
        for dir in [Direction::Long, Direction::Short] {
            for cond in Rule::catalog(dir) {
                Rule::new(dir, vec![cond]).unwrap();
            }
        }
    }

    #[test]
    fn patrones_positivos_y_negativos() {
        // cada patrón con un ejemplo que lo cumple y uno que no
        let casos: Vec<(Pattern, Vec<Bar>, Vec<Bar>)> = vec![
            (Pattern::Doji,
             vec![bar(1.1000, 1.1010, 1.0990, 1.1001)],
             vec![bar(1.1000, 1.1010, 1.0990, 1.1008)]),
            (Pattern::Hammer,
             vec![bar(1.1000, 1.1003, 1.0970, 1.1002)],
             vec![bar(1.1000, 1.1030, 1.0997, 1.1002)]),
            (Pattern::ShootingStar,
             vec![bar(1.1000, 1.1030, 1.0997, 1.0998)],
             vec![bar(1.1000, 1.1003, 1.0970, 1.0998)]),
            (Pattern::BullishEngulfing,
             vec![bar(1.1020, 1.1022, 1.1008, 1.1010), bar(1.1009, 1.1025, 1.1007, 1.1023)],
             vec![bar(1.1020, 1.1022, 1.1008, 1.1010), bar(1.1011, 1.1018, 1.1009, 1.1016)]),
            (Pattern::BearishEngulfing,
             vec![bar(1.1000, 1.1012, 1.0998, 1.1010), bar(1.1011, 1.1013, 1.0995, 1.0997)],
             vec![bar(1.1000, 1.1012, 1.0998, 1.1010), bar(1.1009, 1.1011, 1.1002, 1.1004)]),
            (Pattern::BullishHarami,
             vec![bar(1.1040, 1.1042, 1.0998, 1.1000), bar(1.1010, 1.1022, 1.1008, 1.1020)],
             vec![bar(1.1040, 1.1042, 1.0998, 1.1000), bar(1.1010, 1.1045, 1.1008, 1.1044)]),
            (Pattern::BearishHarami,
             vec![bar(1.1000, 1.1042, 1.0998, 1.1040), bar(1.1030, 1.1032, 1.1018, 1.1020)],
             vec![bar(1.1000, 1.1042, 1.0998, 1.1040), bar(1.1030, 1.1032, 1.0995, 1.0996)]),
            (Pattern::MorningStar,
             vec![bar(1.1040, 1.1042, 1.0998, 1.1000),
                  bar(1.0998, 1.1002, 1.0994, 1.0999),
                  bar(1.1000, 1.1032, 1.0999, 1.1030)],
             vec![bar(1.1040, 1.1042, 1.0998, 1.1000),
                  bar(1.0998, 1.1002, 1.0994, 1.0999),
                  bar(1.1000, 1.1012, 1.0999, 1.1010)]),
            (Pattern::EveningStar,
             vec![bar(1.1000, 1.1042, 1.0998, 1.1040),
                  bar(1.1042, 1.1046, 1.1038, 1.1041),
                  bar(1.1040, 1.1041, 1.1008, 1.1010)],
             vec![bar(1.1000, 1.1042, 1.0998, 1.1040),
                  bar(1.1042, 1.1046, 1.1038, 1.1041),
                  bar(1.1040, 1.1041, 1.1028, 1.1030)]),
            (Pattern::PiercingLine,
             vec![bar(1.1040, 1.1042, 1.0998, 1.1000), bar(1.0995, 1.1025, 1.0993, 1.1023)],
             vec![bar(1.1040, 1.1042, 1.0998, 1.1000), bar(1.0995, 1.1015, 1.0993, 1.1013)]),
            (Pattern::DarkCloudCover,
             vec![bar(1.1000, 1.1042, 1.0998, 1.1040), bar(1.1045, 1.1047, 1.1015, 1.1017)],
             vec![bar(1.1000, 1.1042, 1.0998, 1.1040), bar(1.1045, 1.1047, 1.1025, 1.1027)]),
        ];
        assert_eq!(casos.len(), 11, "los 11 patrones del catálogo");
        for (pattern, positivo, negativo) in casos {
            assert!(pattern.detect(&positivo), "{} debería detectarse", pattern.label_es());
            assert!(!pattern.detect(&negativo), "{} no debería detectarse", pattern.label_es());
            // sin velas suficientes no hay patrón (ni pánico)
            assert!(!pattern.detect(&[]));
        }
    }

    fn serie(n: usize) -> Vec<Bar> {
        (0..n).map(|i| {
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
        }).collect()
    }

    #[test]
    fn plantillas_convertidas_dan_las_mismas_senales_y_resultados() {
        let bars = serie(400);
        let cfg = EngineCfg::default();
        for (tmpl, params) in [
            (Template::MaCross, [5.0, 20.0, 0.0]),
            (Template::RsiReversion, [14.0, 40.0, 60.0]),
            (Template::AtrBreakout, [20.0, 2.0, 3.0]),
        ] {
            for dir in [Direction::Long, Direction::Short] {
                let esperado = evaluate_dir(tmpl, params, &bars, &cfg, dir);
                let rule = Rule::from_template(tmpl, params, dir);
                let obtenido = evaluate_rule(&rule, &bars).unwrap();
                assert_eq!(obtenido, esperado, "señales {tmpl:?} {dir:?}");
                // y el resultado en barras tampoco cambia
                let a = backtest::run_dir(&bars, tmpl, params, &cfg, dir);
                let mut rule_cfg = rule.clone();
                rule_cfg.exit = ExitManagement {
                    sl_atr_mult: cfg.sl_atr_mult,
                    tp_atr_mult: cfg.tp_atr_mult,
                    trailing_atr_mult: cfg.trailing_atr_mult,
                };
                let b = backtest::run_rule(&bars, &rule_cfg, &cfg).unwrap();
                assert_eq!(a.trades.len(), b.trades.len(), "operaciones {tmpl:?} {dir:?}");
                assert!((a.metrics.net_profit - b.metrics.net_profit).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn sin_lookahead_el_futuro_no_cambia_las_senales_pasadas() {
        // regla de 3 condiciones con patrón: las señales de las primeras
        // 200 velas son las mismas aunque el resto de la serie cambie
        let rule = Rule::new(Direction::Long, vec![
            Condition::PriceVsEma { period: 20 },
            Condition::RsiReversion { period: 14, low: 45.0, high: 70.0 },
            Condition::Pattern { pattern: Pattern::Doji },
        ]).unwrap();
        let bars = serie(300);
        let completo = evaluate_rule(&rule, &bars).unwrap();
        let mut alterada = bars.clone();
        for b in alterada.iter_mut().skip(200) {
            b.open *= 1.05; b.high *= 1.05; b.low *= 1.05; b.close *= 1.05;
        }
        let con_futuro_distinto = evaluate_rule(&rule, &alterada).unwrap();
        assert_eq!(&completo[..200], &con_futuro_distinto[..200]);
        // y evaluar solo el prefijo da lo mismo que el prefijo del total
        let prefijo = evaluate_rule(&rule, &bars[..200]).unwrap();
        assert_eq!(&completo[..200], &prefijo[..]);
    }

    #[test]
    fn regla_de_3_condiciones_en_barras_con_pnl_a_mano() {
        // La 55 cierra en 1,1010 con las 3 condiciones activas: la señal de
        // esa vela cerrada se ejecuta en la apertura de la 56 (1,1000).
        // La 57 cierra en 1,0990 (salida por señal) y se ejecuta en la
        // apertura de la 58 (1,1030). P&L = 30,00.
        let t0 = 1_700_006_400i64;
        let mut bars: Vec<Bar> = (0..60).map(|i| Bar {
            time: t0 + i as i64 * 3600,
            open: 1.1000, high: 1.1002, low: 1.0998, close: 1.1000, volume: 100.0,
        }).collect();
        bars[55] = Bar { open: 1.1000, high: 1.1012, low: 1.0998, close: 1.1010, ..bars[55] };
        bars[56] = Bar { open: 1.1000, high: 1.1025, low: 1.0998, close: 1.1020, ..bars[56] };
        bars[57] = Bar { open: 1.1020, high: 1.1032, low: 1.0988, close: 1.0990, ..bars[57] };
        bars[58] = Bar { open: 1.1030, high: 1.1032, low: 1.0988, close: 1.0990, ..bars[58] };
        let mut rule = Rule::new(Direction::Long, vec![
            Condition::PriceVsEma { period: 2 },
            Condition::PriceVsSma { period: 3 },
            Condition::Breakout { lookback: 5 },
        ]).unwrap();
        rule.exit = ExitManagement { sl_atr_mult: 20.0, tp_atr_mult: 0.0, trailing_atr_mult: 0.0 };
        let mut cfg = EngineCfg::default();
        cfg.spread = 0.0; cfg.slippage = 0.0; cfg.commission_per_lot = 0.0;
        let out = backtest::run_rule(&bars, &rule, &cfg).unwrap();
        assert_eq!(out.trades.len(), 1, "una operación: {:?}", out.trades);
        let t = &out.trades[0];
        assert!((t.open_price - 1.1000).abs() < 1e-9, "entrada {}", t.open_price);
        assert!((t.close_price - 1.1030).abs() < 1e-9, "salida {}", t.close_price);
        assert!((t.profit - 30.00).abs() < 1e-6, "P&L {}", t.profit);
    }

    #[test]
    fn regla_guardada_y_antigua_se_cargan() {
        // regla nueva en logic
        let rule = Rule::new(Direction::Short, vec![
            Condition::MacdCross { fast: 12, slow: 26, signal: 9 },
            Condition::Pattern { pattern: Pattern::ShootingStar },
        ]).unwrap();
        let logic = rule.to_json().to_string();
        let cargada = Rule::from_saved(Some(&logic), None, None, Direction::Short, None).unwrap();
        assert_eq!(cargada, rule);
        // estrategia antigua: plantilla + params, sin regla
        let antigua = Rule::from_saved(
            Some(r#"{"template":"MaCross","direction":"long"}"#),
            Some(r#"{"p":[5,20,0],"direction":"long"}"#),
            Some(1), Direction::Long, None,
        ).unwrap();
        assert_eq!(antigua.conditions, vec![Condition::MaCross { fast: 5, slow: 20 }]);
        // regla guardada con 4 condiciones: error claro, no sustitución
        let mala = r#"{"rule":{"direction":"long","conditions":[
            {"kind":"ma_cross","fast":5,"slow":20},
            {"kind":"price_vs_ema","period":50},
            {"kind":"price_vs_sma","period":50},
            {"kind":"breakout","lookback":20}]}}"#;
        assert!(Rule::from_saved(Some(mala), None, None, Direction::Long, None).is_err());
    }
}
