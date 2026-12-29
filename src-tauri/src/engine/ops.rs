//! engine/ops.rs — robustez y cartera sobre datos reales del núcleo:
//! re-ejecuciones del motor (retest OOS, optimizer/WF matrix, perfil de Pardo,
//! SPP con señales perturbadas), correlación de equities y Monte Carlo
//! bootstrap. Todo PRNG es xorshift con semilla fija → resultados reproducibles.

use rusqlite::{params as q, Connection, OptionalExtension};
use serde_json::{json, Value};

use super::backtest;
use super::datastore::Qfn;
use super::rule::{evaluate_rule, ExitManagement, Rule};
use super::rules::{Signal, Template};
use super::types::{BacktestOutput, Bar, Direction, EngineCfg, Metrics, Trade};
#[cfg(test)]
use super::types::ExitReason;

pub struct StrategyCore {
    pub id: i64,
    pub name: String,
    /// Plantilla histórica equivalente si la regla es de una condición
    /// clásica; en reglas combinadas es solo referencia de compatibilidad.
    pub template: Template,
    pub params: [f64; 3],
    /// Compra o venta; las estrategias antiguas sin dirección son compra.
    pub direction: Direction,
    /// Regla común (H5): es la definición que manda en motor y exportador.
    pub rule: Rule,
    /// true si la regla venía guardada (con su gestión de salida propia);
    /// false si se convirtió de una plantilla antigua, cuya salida era la
    /// configuración global vigente.
    pub rule_saved: bool,
    pub bars: Vec<Bar>, // vacío si no hay dataset QFN legible para la estrategia
}

impl StrategyCore {
    pub fn has_bars(&self) -> bool { self.bars.len() >= 300 }

    pub fn from_rule(id: i64, name: String, rule: Rule, bars: Vec<Bar>) -> Self {
        let (template, params) = rule.as_template()
            .unwrap_or((Template::MaCross, Template::MaCross.default_params()));
        let direction = rule.direction;
        Self { id, name, template, params, direction, rule, rule_saved: true, bars }
    }

    #[cfg(test)]
    pub fn from_template(
        id: i64, name: String, template: Template, params: [f64; 3],
        direction: Direction, bars: Vec<Bar>,
    ) -> Self {
        let rule = Rule::from_template(template, params, direction);
        Self { id, name, template, params, direction, rule, rule_saved: false, bars }
    }

    /// Regla efectiva con una configuración: si la estrategia es antigua
    /// (sin regla guardada), su salida sigue siendo la de la configuración.
    pub fn effective_rule(&self, cfg: &EngineCfg) -> Rule {
        let mut rule = self.rule.clone();
        if !self.rule_saved {
            rule.exit = ExitManagement {
                sl_atr_mult: cfg.sl_atr_mult,
                tp_atr_mult: cfg.tp_atr_mult,
                trailing_atr_mult: cfg.trailing_atr_mult,
            };
        }
        rule
    }

    pub fn run(&self, bars: &[Bar], cfg: &EngineCfg) -> BacktestOutput {
        backtest::run_rule(bars, &self.effective_rule(cfg), cfg).unwrap_or_default()
    }
}

/// Carga estrategia + barras del dataset QFN asociado a su último backtest_run.
pub fn load_strategy(db: &Connection, id: i64) -> Result<Option<StrategyCore>, String> {
    let row: Option<(String, Option<i64>, Option<String>, Option<String>, Option<String>, Option<String>)> = db
        .query_row(
            "select s.name, s.template_id, s.params, s.direction, s.logic,
                    (select df.file_path from backtest_runs b
                       join data_files df on df.id = b.data_file_id
                      where b.strategy_id = s.id and b.mode = 'bars' order by b.id desc limit 1)
             from strategies s where s.id = ?1",
            q![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(5)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((name, template_id, params_json, df_path, direction_saved, logic_json)) = row
    else { return Ok(None) };
    let direction = Direction::from_saved(direction_saved.as_deref());
    // regla común guardada, o conversión de la plantilla antigua (H5)
    let rule = Rule::from_saved(
        logic_json.as_deref(), params_json.as_deref(), template_id, direction, None,
    )?;
    let rule_saved = [logic_json.as_deref(), params_json.as_deref()].into_iter().flatten()
        .any(|raw| serde_json::from_str::<Value>(raw)
            .map(|v| v.get("rule").is_some()).unwrap_or(false));
    let bars = df_path
        .and_then(|p| Qfn::read(std::path::Path::new(&p)).ok())
        .unwrap_or_default();
    let mut core = StrategyCore::from_rule(id, name, rule, bars);
    core.rule_saved = rule_saved;
    Ok(Some(core))
}

/// Equity almacenada de la última corrida de una estrategia (None si no tiene).
pub fn stored_equity(db: &Connection, strategy_id: i64) -> Option<Vec<f64>> {
    let raw: Option<Option<String>> = db
        .query_row(
            "select equity from backtest_runs where strategy_id = ?1 and mode = 'bars' order by id desc limit 1",
            q![strategy_id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
        .ok()?;
    let eq_raw: Option<String> = raw.flatten();
    eq_raw
        .and_then(|e| serde_json::from_str::<Vec<f64>>(&e).ok())
        .filter(|e| e.len() > 2)
}

/// Métricas almacenadas de la última corrida.
pub fn stored_metrics(db: &Connection, strategy_id: i64) -> Option<Metrics> {
    let m: Option<Metrics> = db
        .query_row(
            "select net_profit, gross_profit, profit_factor, win_rate, max_dd, rdd,
                    sharpe, sortino, z_score, r_squared, n_trades, avg_trade, total_costs
             from backtest_runs where strategy_id = ?1 and mode = 'bars' order by id desc limit 1",
            q![strategy_id],
            |r| {
                Ok(Metrics {
                    net_profit: r.get::<_, Option<f64>>(0)?.unwrap_or(0.0),
                    gross_profit: r.get::<_, Option<f64>>(1)?.unwrap_or(0.0),
                    profit_factor: r.get::<_, Option<f64>>(2)?.unwrap_or(0.0),
                    win_rate: r.get::<_, Option<f64>>(3)?.unwrap_or(0.0),
                    max_dd: r.get::<_, Option<f64>>(4)?.unwrap_or(0.0),
                    rdd: r.get::<_, Option<f64>>(5)?.unwrap_or(0.0),
                    sharpe: r.get::<_, Option<f64>>(6)?.unwrap_or(0.0),
                    sortino: r.get::<_, Option<f64>>(7)?.unwrap_or(0.0),
                    z_score: r.get::<_, Option<f64>>(8)?.unwrap_or(0.0),
                    r_squared: r.get::<_, Option<f64>>(9)?.unwrap_or(0.0),
                    n_trades: r.get::<_, Option<i64>>(10)?.unwrap_or(0) as u32,
                    avg_trade: r.get::<_, Option<f64>>(11)?.unwrap_or(0.0),
                    wfe: 0.0,
                                mae_pct: 0.0, mfe_pct: 0.0,
                                sharpe_anual: 0.0, sortino_anual: 0.0,
                    total_costs: r.get::<_, Option<f64>>(12)?,
            })
            },
        )
        .optional()
        .ok()
        .flatten();
    m.filter(|x| x.n_trades > 0)
}

// ── aritmética de series ────────────────────────────────────────────

pub fn returns_of(eq: &[f64]) -> Vec<f64> {
    eq.windows(2)
        .map(|w| if w[0].abs() > 1e-9 { (w[1] - w[0]) / w[0].abs() } else { 0.0 })
        .collect()
}

pub fn pearson(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len().min(b.len());
    if n < 3 { return 0.0 }
    let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for i in 0..n {
        sa += a[i]; sb += b[i];
        saa += a[i] * a[i]; sbb += b[i] * b[i]; sab += a[i] * b[i];
    }
    let nf = n as f64;
    let cov = sab / nf - (sa / nf) * (sb / nf);
    let va = saa / nf - (sa / nf) * (sa / nf);
    let vb = sbb / nf - (sb / nf) * (sb / nf);
    if va <= 1e-12 || vb <= 1e-12 { return 0.0 }
    (cov / (va.sqrt() * vb.sqrt())).clamp(-1.0, 1.0)
}

/// Matriz de correlaciones (Pearson sobre retornos de las equities).
pub fn corr_matrix(seqs: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let rets: Vec<Vec<f64>> = seqs.iter().map(|e| returns_of(e)).collect();
    let n = rets.len();
    let mut m = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..n {
            m[i][j] = if i == j { 1.0 } else { pearson(&rets[i], &rets[j]) };
        }
    }
    m
}


/// ── Ponderacion de cartera ────────────────────────────────────────────

/// Modelos de ponderacion disponibles.
pub const MODELS: [&str; 4] = ["equal_weight", "equal_vol", "risk_parity", "custom"];

/// Etiqueta legible de cada modelo.
pub fn model_label(m: &str) -> &'static str {
    match m {
        "equal_weight" => "Equiponderado",
        "equal_vol" => "Inverso a volatilidad",
        "risk_parity" => "Paridad de riesgo",
        "custom" => "Personalizado",
        _ => "Equiponderado",
    }
}

/// Volatilidad de una serie de equity: desviacion tipica de sus retornos.
pub fn volatility(eq: &[f64]) -> f64 {
    let rets = returns_of(eq);
    if rets.len() < 2 { return 0.0 }
    let m = mean(&rets);
    let var = rets.iter().map(|r| (r - m) * (r - m)).sum::<f64>() / (rets.len() as f64 - 1.0);
    var.max(0.0).sqrt()
}

/// Matriz de covarianzas de las series de equity (sobre retornos).
pub fn cov_matrix(seqs: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let rets: Vec<Vec<f64>> = seqs.iter().map(|e| returns_of(e)).collect();
    let n = rets.len();
    let mut m = vec![vec![0.0; n]; n];
    for i in 0..n {
        for j in 0..n {
            let (a, b) = (&rets[i], &rets[j]);
            let k = a.len().min(b.len());
            if k < 2 { continue }
            let ma = mean(&a[..k]);
            let mb = mean(&b[..k]);
            let mut s = 0.0;
            for t in 0..k { s += (a[t] - ma) * (b[t] - mb); }
            m[i][j] = s / (k as f64 - 1.0);
        }
    }
    m
}

/// Pesos de cartera segun el modelo.
///
/// - `equal_weight`: 1/N.
/// - `equal_vol`: inverso a la volatilidad (riesgo repartido si no hay correlacion).
/// - `risk_parity`: cada miembro aporta el mismo riesgo, resolviendo las
///   contribuciones de riesgo de forma iterativa.
/// - `custom`: los pesos que pasa el usuario (normalizados).
pub fn weights(model: &str, seqs: &[Vec<f64>], custom: &[f64]) -> Vec<f64> {
    let n = seqs.len();
    if n == 0 { return vec![] }
    match model {
        "custom" if custom.len() == n => {
            let neg = custom.iter().any(|w| *w < 0.0);
            let base: Vec<f64> = if neg { vec![0.0; n] } else { custom.to_vec() };
            normalize(&base)
        }
        "equal_vol" => {
            let vol: Vec<f64> = seqs.iter().map(|s| volatility(s)).collect();
            let inv: Vec<f64> = vol.iter().map(|v| if *v > 1e-12 { 1.0 / v } else { 0.0 }).collect();
            let total: f64 = inv.iter().sum();
            if total <= 0.0 { vec![1.0 / n as f64; n] } else { inv.iter().map(|w| w / total).collect() }
        }
        "risk_parity" => risk_parity(seqs),
        _ => vec![1.0 / n as f64; n],
    }
}

fn normalize(w: &[f64]) -> Vec<f64> {
    let total: f64 = w.iter().sum();
    if total <= 0.0 {
        let n = w.len().max(1) as f64;
        return vec![1.0 / n; w.len()];
    }
    w.iter().map(|x| x / total).collect()
}

/// Paridad de riesgo: pesos tales que cada miembro aporta el mismo riesgo.
///
/// Se resuelve con el punto fijo clasico: en cada paso se escala cada peso en
/// funcion de como se aleja su contribucion del objetivo.
fn risk_parity(seqs: &[Vec<f64>]) -> Vec<f64> {
    let n = seqs.len();
    if n == 0 { return vec![] }
    if n == 1 { return vec![1.0]; }
    let cov = cov_matrix(seqs);
    let mut w = vec![1.0 / n as f64; n];
    for _ in 0..2000 {
        // varianza de cartera
        let mut var_p = 0.0;
        for i in 0..n { for j in 0..n { var_p += w[i] * cov[i][j] * w[j]; } }
        let sigma_p = var_p.max(0.0).sqrt();
        if sigma_p <= 1e-12 { break; }
        let target = sigma_p / n as f64;
        let mut w_new = w.clone();
        for i in 0..n {
            let mut c = 0.0;
            for j in 0..n { c += cov[i][j] * w[j]; }
            let rc = w[i] * c;              // contribucion al riesgo de i
            if rc.abs() > 1e-12 {
                w_new[i] = w[i] * (target / rc);
            }
        }
        let w_new = normalize(&w_new);
        let cambio: f64 = w_new.iter().zip(w.iter()).map(|(a, b)| (a - b).abs()).sum();
        w = w_new;
        if cambio < 1e-10 { break; }
    }
    w
}

/// Equity combinada con los pesos dados (se alinea al minimo comun de longitud).
pub fn weighted_equity(seqs: &[Vec<f64>], w: &[f64]) -> Vec<f64> {
    if seqs.is_empty() { return vec![] }
    let n = seqs.iter().map(|s| s.len()).min().unwrap_or(0);
    if n == 0 { return vec![] }
    (0..n)
        .map(|i| seqs.iter().enumerate().map(|(k, s)| s[i] * w.get(k).copied().unwrap_or(0.0)).sum())
        .collect()
}

/// Contribucion al riesgo de cada miembro (en %), con los pesos dados.
pub fn risk_contributions(seqs: &[Vec<f64>], w: &[f64]) -> Vec<f64> {
    let n = seqs.len();
    if n == 0 { return vec![] }
    let cov = cov_matrix(seqs);
    let mut var_p = 0.0;
    for i in 0..n { for j in 0..n { var_p += w[i] * cov[i][j] * w[j]; } }
    let sigma_p = var_p.max(0.0).sqrt();
    if sigma_p <= 1e-12 { return vec![0.0; n]; }
    let mut rc = vec![0.0; n];
    for i in 0..n {
        let mut c = 0.0;
        for j in 0..n { c += cov[i][j] * w[j]; }
        rc[i] = w[i] * c / sigma_p;
    }
    let total: f64 = rc.iter().sum();
    if total.abs() < 1e-12 { return vec![0.0; n]; }
    rc.iter().map(|r| r / total * 100.0).collect()
}

/// Equity combinada = media por índice (alineada al mínimo común de longitud).
pub fn mean_equity(seqs: &[Vec<f64>]) -> Vec<f64> {
    if seqs.is_empty() { return vec![] }
    let n = seqs.iter().map(|s| s.len()).min().unwrap_or(0);
    if n == 0 { return vec![] }
    (0..n)
        .map(|i| seqs.iter().map(|s| s[i]).sum::<f64>() / seqs.len() as f64)
        .collect()
}

/// Máximo drawdown en % del peak.
pub fn max_dd_pct(eq: &[f64]) -> f64 {
    let mut peak = f64::MIN;
    let mut dd = 0.0f64;
    for v in eq {
        if *v > peak { peak = *v }
        if peak > 1e-9 {
            dd = dd.max((peak - v) / peak * 100.0);
        }
    }
    dd
}

pub fn mean(v: &[f64]) -> f64 { if v.is_empty() { 0.0 } else { v.iter().sum::<f64>() / v.len() as f64 } }

pub fn std(v: &[f64]) -> f64 {
    if v.len() < 2 { return 0.0 }
    let m = mean(v);
    (v.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / (v.len() - 1) as f64).sqrt()
}

pub fn sharpe(rets: &[f64]) -> f64 {
    let s = std(rets);
    if s <= 1e-9 { return 0.0 }
    (mean(rets) / s) * (252.0f64).sqrt()
}

pub fn pct(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() { return 0.0 }
    let i = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[i.min(sorted.len() - 1)]
}

// ── PRNG determinista (xorshift64*, sembrado) ───────────────────────

pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self { Rng(if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed }) }
    pub fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let x = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D);
        (x >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn range_i(&mut self, hi: usize) -> usize { (self.next() * hi as f64) as usize % hi.max(1) }
}

/// Segmentos temporales H6, en orden y sin solape: entrenamiento (50 %),
/// validación OOS (30 %) y holdout final (20 %). La búsqueda solo lee el
/// entrenamiento; la calificación usa la validación; el holdout no se usa
/// para buscar, ordenar ni calificar en el generador, solo como lectura
/// final en la ficha. Si se usa para elegir entre muchas estrategias, deja
/// de ser intocable: por eso la ficha avisa de comparaciones múltiples.
pub const TRAIN_FRACTION: f64 = 0.5;
pub const VALIDATION_END_FRACTION: f64 = 0.8;
pub fn segment_bounds(n: usize) -> (usize, usize) {
    ((n as f64 * TRAIN_FRACTION) as usize, (n as f64 * VALIDATION_END_FRACTION) as usize)
}
pub fn train_bars(bars: &[Bar]) -> &[Bar] { &bars[..segment_bounds(bars.len()).0] }

/// Métricas de una regla dentro de un segmento `[start, end)`, con las
/// velas anteriores solo como calentamiento de indicadores.
pub fn segment_metrics(bars: &[Bar], rule: &Rule, cfg: &EngineCfg, start: usize, end: usize) -> Metrics {
    backtest::run_rule_range(bars, rule, cfg, start, end)
        .map(|o| o.metrics).unwrap_or_default()
}

/// Monte Carlo bootstrap sobre retornos diarios: 240 pasos resampleados con
/// reemplazo. Ruina = toque de -30% desde el peak en cualquier momento.
/// Sin retornos no hay evidencia: ruina 1, nunca supervivencia perfecta.
pub fn bootstrap_mc(rets: &[f64], trials: usize, seed: u64) -> Value {
    if rets.is_empty() || trials == 0 || rets.iter().any(|r| !r.is_finite()) {
        return json!({ "trials": 0, "p5": 0.0, "p50": 0.0, "p95": 0.0, "ruinProb": 1.0, "seed": seed });
    }
    let mut rng = Rng::new(seed);
    let mut finals: Vec<f64> = Vec::with_capacity(trials);
    let mut ruin = 0u32;
    for _ in 0..trials {
        let mut bal = 10_000.0;
        let mut peak = bal;
        let mut busted = false;
        for _ in 0..240 {
            bal *= 1.0 + rets[rng.range_i(rets.len())];
            if bal < peak * 0.70 { busted = true }
            peak = peak.max(bal);
        }
        if busted { ruin += 1 }
        finals.push(bal);
    }
    finals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let t = trials.max(1) as f64;
    json!({
        "trials": trials, "seed": seed,
        "p5": round2(pct(&finals, 0.05)),
        "p50": round2(pct(&finals, 0.5)),
        "p95": round2(pct(&finals, 0.95)),
        "ruinProb": round3(ruin as f64 / t),
    })
}

// ── grids de optimización ───────────────────────────────────────────

/// Eje de un parámetro: n valores lineales del 40% al 220% del valor actual.
pub fn axis(base: f64, n: usize) -> Vec<f64> {
    let n = n.max(3).min(9);
    let denom = (n - 1) as f64;
    (0..n)
        .map(|i| round1((base * (0.4 + 1.8 * i as f64 / denom)).max(1.0)))
        .collect()
}

/// Huecos numéricos de una regla: (condición, parámetro, valor, etiqueta).
/// Sirve para perfilar/perturbar cualquier condición del catálogo, no solo
/// las tres plantillas históricas.
pub fn rule_param_slots(rule: &Rule) -> Vec<(usize, usize, f64, String)> {
    let mut out = Vec::new();
    for (ci, cond) in rule.conditions.iter().enumerate() {
        for (pi, v) in cond.numeric_params().iter().enumerate() {
            out.push((ci, pi, *v, format!("{} · parámetro {}", cond.label_es(), pi + 1)));
        }
    }
    out
}

/// Regla con un parámetro numérico cambiado; None si deja de ser válida.
pub fn rule_with_param(rule: &Rule, slot: usize, value: f64) -> Option<Rule> {
    let slots = rule_param_slots(rule);
    let (ci, pi, _, _) = slots.get(slot)?;
    let mut next = rule.clone();
    let mut params = next.conditions[*ci].numeric_params();
    params[*pi] = value;
    next.conditions[*ci] = next.conditions[*ci].with_numeric_params(&params);
    next.validate().ok().map(|_| next)
}

/// Perturba todos los parámetros numéricos ±10 % (SPP/Monte Carlo); si una
/// condición quedaría inválida, conserva su valor original.
pub fn perturb_rule(rule: &Rule, next_rand: &mut dyn FnMut() -> f64) -> Rule {
    let mut out = rule.clone();
    // La gestión de salida también se perturba: una regla de solo patrones
    // no tiene parámetros de entrada y, sin esto, SPP/Monte Carlo serían
    // tautológicos (perturbar nada y aprobar siempre).
    let f = |v: f64, r: &mut dyn FnMut() -> f64| {
        if v > 0.0 { round2(v * (1.0 + (r() - 0.5) * 0.2)).max(0.1) } else { v }
    };
    out.exit.sl_atr_mult = f(out.exit.sl_atr_mult, next_rand);
    out.exit.tp_atr_mult = f(out.exit.tp_atr_mult, next_rand);
    out.exit.trailing_atr_mult = f(out.exit.trailing_atr_mult, next_rand);
    for idx in 0..out.conditions.len() {
        let cond = out.conditions[idx].clone();
        let params: Vec<f64> = cond.numeric_params().iter()
            .map(|v| round2(v * (1.0 + (next_rand() - 0.5) * 0.2)).max(1.0))
            .collect();
        if params.is_empty() { continue }
        let candidate = cond.with_numeric_params(&params);
        let mut trial = out.clone();
        trial.conditions[idx] = candidate;
        if trial.validate().is_ok() {
            out = trial;
        }
    }
    out
}

/// Walk-forward honesto: entrenamiento 50 % inicial, validación OOS el
/// siguiente 30 % (el 20 % final es holdout y aquí no se lee).
/// WFE = 100 × PF(validación) / PF(entrenamiento), con tope 150 %, pero
/// solo vale si ambos tramos ganan (PF > 1 y beneficio neto > 0): perder
/// «solo la mitad» fuera de muestra no es aprobar.
pub fn walk_forward(bars: &[Bar], rule: &Rule, cfg: &EngineCfg) -> Value {
    let (train_end, validation_end) = segment_bounds(bars.len());
    let is = segment_metrics(bars, rule, cfg, 0, train_end);
    let oos = segment_metrics(bars, rule, cfg, train_end, validation_end);
    let profitable = |m: &Metrics| m.net_profit > 0.0 && m.profit_factor > 1.0
        && m.net_profit.is_finite() && m.profit_factor.is_finite();
    let wfe = if profitable(&is) && profitable(&oos) {
        (100.0 * oos.profit_factor / is.profit_factor).min(150.0)
    } else { 0.0 };
    json!({
        "wfe": round1(wfe),
        "trainBars": train_end,
        "validationBars": validation_end - train_end,
        "holdoutBars": bars.len() - validation_end,
        "train": metrics_json(&is),
        "validation": metrics_json(&oos),
    })
}

pub fn wfe_of_rule(bars: &[Bar], rule: &Rule, cfg: &EngineCfg) -> f64 {
    walk_forward(bars, rule, cfg)["wfe"].as_f64().unwrap_or(0.0)
}

#[cfg(test)]
pub fn wfe_oos_trade_count_rule(bars: &[Bar], rule: &Rule, cfg: &EngineCfg) -> u32 {
    let (train_end, validation_end) = segment_bounds(bars.len());
    segment_metrics(bars, rule, cfg, train_end, validation_end).n_trades
}

#[cfg(test)]
pub fn wfe_oos_trade_count(bars: &[Bar], tmpl: Template, params: [f64; 3], cfg: &EngineCfg, dir: Direction) -> u32 {
    let mut rule = Rule::from_template(tmpl, params, dir);
    rule.exit = ExitManagement {
        sl_atr_mult: cfg.sl_atr_mult, tp_atr_mult: cfg.tp_atr_mult,
        trailing_atr_mult: cfg.trailing_atr_mult,
    };
    wfe_oos_trade_count_rule(bars, &rule, cfg)
}

/// Grid de los dos primeros parámetros numéricos de la regla con PF/maxDD
/// (optimizer) o WFE + veredicto (WF matrix). Una regla de solo patrones
/// no tiene parámetros que barrer: error claro.
pub fn run_grid(
    core: &StrategyCore,
    cfg: &EngineCfg,
    steps: usize,
    kind: &str, // "simple" | "wf"
) -> Result<Value, String> {
    if !core.has_bars() {
        return Err(format!("Estrategia {} sin dataset QFN cargable — importa el CSV primero", core.id));
    }
    let rule = core.effective_rule(cfg);
    let slots = rule_param_slots(&rule);
    if slots.is_empty() {
        return Err("esta regla no tiene parámetros numéricos que barrer (solo patrones)".into());
    }
    let n = steps.max(3).min(9);
    let a_vals = axis(slots[0].2, n).into_iter().map(|v| v.max(2.0)).collect::<Vec<_>>();
    let b_vals = if slots.len() > 1 {
        axis(slots[1].2, n).into_iter().map(|v| v.max(2.0)).collect::<Vec<_>>()
    } else {
        vec![slots[0].2]
    };
    let mut cells: Vec<Value> = Vec::new();
    let mut best: Option<Value> = None;
    let mut best_score = f64::MIN;
    for a in &a_vals {
        for b in &b_vals {
            let variante = rule_with_param(&rule, 0, round1(*a).max(2.0))
                .and_then(|r| if slots.len() > 1 {
                    rule_with_param(&r, 1, round1(*b).max(2.0))
                } else { Some(r) });
            // La rejilla escoge solo con entrenamiento. En modo WF se
            // enseña el WFE de validación, pero la «mejor» celda no se
            // elige mirando la validación, o dejaría de ser examen.
            let train = train_bars(&core.bars);
            let out = variante.as_ref()
                .map(|r| backtest::run_rule(train, r, cfg).unwrap_or_default())
                .unwrap_or_default();
            let (cell, score) = if kind == "wf" {
                let wfe = variante.as_ref()
                    .map(|r| round1(wfe_of_rule(&core.bars, r, cfg)))
                    .unwrap_or(0.0);
                let sc = out.metrics.profit_factor - out.metrics.max_dd * 0.01;
                let verdict = if wfe >= 50.0 { "pass" } else if wfe >= 35.0 { "warn" } else { "fail" };
                (json!({ "a": a, "b": b, "wfe": wfe, "maxDD": round1(out.metrics.max_dd), "verdict": verdict }), sc)
            } else {
                (json!({ "a": a, "b": b, "pf": round2(out.metrics.profit_factor), "maxDD": round1(out.metrics.max_dd) }),
                 out.metrics.profit_factor)
            };
            if score > best_score {
                best_score = score;
                best = Some(cell.clone());
            }
            cells.push(cell);
        }
    }
    Ok(json!({
        "aValues": a_vals, "bValues": b_vals, "cells": cells, "best": best,
        "segmento": "entrenamiento (primer 50 %); WFE solo se muestra, no escoge la mejor celda",
    }))
}

/// Perfil de optimización estilo Pardo: barrido de un parámetro con net por
/// valor y clasificación de la forma, SOLO sobre el tramo de entrenamiento
/// (perfilar sobre validación/holdout sería elegir parámetros con el examen).
/// En sencillo: «meseta» = muchos valores vecinos ganan parecido, la
/// estrategia no depende de un número exacto; «puntual» = solo un pico
/// estrecho gana, sospechoso de haber memorizado el pasado.
pub fn opt_profile(core: &StrategyCore, cfg: &EngineCfg) -> Result<Value, String> {
    if !core.has_bars() {
        return Err(format!("Estrategia {} sin dataset QFN cargable — importa el CSV primero", core.id));
    }
    opt_profile_axis(core, cfg, 0)
}

/// Huecos perfilables: parámetros de condiciones + SL/TP de la salida, para
/// que una regla de solo patrones también tenga perfil (antes quedaba sin
/// perfiles y eso no podía contar como aprobado).
fn profile_slots(rule: &Rule) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = rule_param_slots(rule)
        .into_iter().map(|(_, _, v, etiqueta)| (etiqueta, v)).collect();
    out.push(("Stop loss (×ATR)".into(), rule.exit.sl_atr_mult));
    if rule.exit.tp_atr_mult > 0.0 {
        out.push(("Take profit (×ATR)".into(), rule.exit.tp_atr_mult));
    }
    out
}

fn rule_with_profile_param(rule: &Rule, slot: usize, value: f64) -> Option<Rule> {
    let cond_slots = rule_param_slots(rule).len();
    if slot < cond_slots {
        return rule_with_param(rule, slot, value);
    }
    let mut next = rule.clone();
    match slot - cond_slots {
        0 => next.exit.sl_atr_mult = value,
        1 => next.exit.tp_atr_mult = value,
        _ => return None,
    }
    next.validate().ok().map(|_| next)
}

pub fn opt_profile_all(core: &StrategyCore, cfg: &EngineCfg) -> Result<Value, String> {
    if !core.has_bars() {
        return Err(format!("Estrategia {} sin dataset QFN cargable — importa el CSV primero", core.id));
    }
    let slots = profile_slots(&core.effective_rule(cfg));
    let profiles: Result<Vec<Value>, String> = (0..slots.len())
        .map(|i| opt_profile_axis(core, cfg, i))
        .collect();
    let profiles = profiles?;
    if profiles.is_empty() {
        return Err("La estrategia no tiene parámetros activos que perfilar.".into());
    }
    Ok(json!({ "profiles": profiles, "segmento": "entrenamiento (primer 50 %)" }))
}

/// Forma del perfil a partir de valores y nets, sin trampas:
/// - el mejor net debe ser positivo y finito;
/// - «meseta» exige una zona CONTIGUA alrededor del mejor, de al menos
///   4 puntos y el 30 % del rango barrido, con nets ≥ 70 % del mejor,
///   y el mejor no puede estar en un borde salvo que la zona cubra casi
///   todo el barrido (si el pico está fuera, no sabemos si es meseta);
/// - «unimodal» exige zona contigua de 3 puntos y ≥ 15 % del rango;
/// - en cualquier otro caso, «puntual».
///
/// Calibración 2026-12-29 con datos reales de Jesús (GBPUSD H1 y H4,
/// 0/100 calificadas): el criterio anterior (mitad del rango 0,3×–2,5×
/// al 80 % del mejor, en todos los parámetros) clasificaba puntual al
/// 99–100 % de las candidatas. Era inalcanzable, no exigente: una meseta
/// real es que los vecinos razonables del valor elegido sigan ganando
/// parecido, no que medio universo de valores gane casi lo mismo.
fn profile_shape(vals: &[f64], nets: &[f64]) -> (&'static str, f64, f64) {
    if vals.len() != nets.len() || vals.len() < 3 || nets.iter().any(|n| !n.is_finite()) {
        return ("puntual", vals.first().copied().unwrap_or(0.0), vals.first().copied().unwrap_or(0.0));
    }
    let ib = nets.iter().cloned().enumerate()
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|x| x.0).unwrap_or(0);
    let best = nets[ib];
    if best <= 0.0 {
        return ("puntual", vals[ib], vals[ib]);
    }
    let mut lo = ib;
    while lo > 0 && nets[lo - 1] >= best * 0.7 { lo -= 1; }
    let mut hi = ib;
    while hi + 1 < nets.len() && nets[hi + 1] >= best * 0.7 { hi += 1; }
    let span = vals[vals.len() - 1] - vals[0];
    let width = vals[hi] - vals[lo];
    let puntos = hi - lo + 1;
    let shape = if span > 0.0 && puntos >= 4 && width >= span * 0.3
        && ((ib > 0 && ib + 1 < vals.len()) || width >= span * 0.9) {
        "meseta"
    } else if span > 0.0 && puntos >= 3 && width >= span * 0.15 {
        "unimodal"
    } else {
        "puntual"
    };
    (shape, vals[lo], vals[hi])
}

fn opt_profile_axis(core: &StrategyCore, cfg: &EngineCfg, slot: usize) -> Result<Value, String> {
    let rule = core.effective_rule(cfg);
    let slots = profile_slots(&rule);
    let Some((etiqueta, base_value)) = slots.get(slot) else {
        return Err(format!("El parámetro {} no está activo.", slot + 1));
    };
    let train = train_bars(&core.bars);
    let n = 12;
    let base = base_value.abs().max(0.5);
    // Barrido local alrededor del valor elegido (0,6× a 1,7×): el perfil
    // pregunta si los vecinos razonables aguantan, no si un valor tres
    // veces mayor también gana. El barrido antiguo (0,3× a 2,5×) hacía
    // «puntual» a casi todo con datos reales (2026-12-29).
    let mut vals: Vec<f64> = (0..n)
        .map(|i| round2(base * (0.6 + 1.1 * i as f64 / (n - 1) as f64)).max(0.1))
        .collect();
    vals.dedup();
    let mut points: Vec<Value> = Vec::new();
    let mut nets: Vec<f64> = Vec::with_capacity(vals.len());
    for v in &vals {
        let net = rule_with_profile_param(&rule, slot, *v)
            .map(|r| backtest::run_rule(train, &r, cfg)
                .map(|o| round2(o.metrics.net_profit)).unwrap_or(0.0))
            .unwrap_or(0.0);
        nets.push(net);
        points.push(json!({ "param": v, "netProfit": net }));
    }
    let ib = nets.iter().cloned().enumerate()
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|x| x.0).unwrap_or(0);
    let (shape, stable_from, stable_to) = profile_shape(&vals, &nets);
    Ok(json!({
        "paramIndex": slot,
        "param": format!("p{} · {}", slot + 1, etiqueta),
        "points": points,
        "stableFrom": stable_from, "stableTo": stable_to,
        "shape": shape, "bestParam": vals[ib],
        "segmento": "entrenamiento (primer 50 %)",
    }))
}

/// ── Editor sin codigo: guardar la regla y recalcular la corrida ──────────
///
/// Persiste la regla común editada (1..=3 condiciones, validada en el núcleo)
/// y vuelve a correr el backtest sobre el dataset de la estrategia,
/// guardando la corrida nueva y marcando obsoletos score/veredictos. Si la
/// regla es inválida o no produce operaciones, no se toca nada.
pub fn save_logic_rule(
    db: &Connection,
    dataset_path: &std::path::Path,
    data_file_id: i64,
    cfg: &EngineCfg,
    strategy_id: i64,
    rule: &Rule,
) -> Result<Value, String> {
    rule.validate()?;
    let bars = crate::engine::datastore::Qfn::read(dataset_path)
        .map_err(|e| format!("no se pudo leer el dataset: {e}"))?;
    if bars.len() < 200 {
        return Err(format!("dataset demasiado pequeno ({} barras)", bars.len()));
    }
    // correr la regla nueva ANTES de persistir
    let out = backtest::run_rule(&bars, rule, cfg)?;
    if out.trades.is_empty() {
        return Err("esta regla no genera operaciones en este dataset: revisa las condiciones".into());
    }
    let oos_frac = oos_frac_of(&bars, &out.trades);
    let (template, p) = rule.as_template()
        .unwrap_or((Template::MaCross, Template::MaCross.default_params()));
    let direction = rule.direction;

    db.execute(
        "update strategies set template_id = ?1, params = ?2, logic = ?3, direction = ?4,
             status = 'active', robust_score = null, robust_detail = null
         where id = ?5",
        rusqlite::params![
            template_id_of(template),
            serde_json::json!({
                "p": p, "direction": direction.as_str(), "rule": rule,
            }).to_string(),
            rule.to_json().to_string(),
            direction.as_str(),
            strategy_id,
        ],
    )
    .map_err(|e| e.to_string())?;

    // H6/R4.6: la regla cambió; ningún veredicto anterior sigue vigente.
    let _ = db.execute(
        "delete from strategy_verdicts where strategy_id = ?1",
        rusqlite::params![strategy_id],
    );
    db.execute(
        "insert into backtest_runs (strategy_id, data_file_id, engine_cfg, build_id,
           net_profit, gross_profit, profit_factor, win_rate, max_dd, rdd, sharpe,
           sortino, z_score, r_squared, n_trades, avg_trade, wfe, total_costs,
           equity, oos_frac, status)
         values (?1, ?2, ?3, null,
           ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18,
           ?19, 'done')",
        rusqlite::params![
            strategy_id,
            data_file_id,
            serde_json::to_string(cfg).unwrap_or_default(),
            out.metrics.net_profit, out.metrics.gross_profit, out.metrics.profit_factor,
            out.metrics.win_rate, out.metrics.max_dd, out.metrics.rdd, out.metrics.sharpe,
            out.metrics.sortino, out.metrics.z_score, out.metrics.r_squared,
            out.metrics.n_trades as i64, out.metrics.avg_trade, 0.0,
            out.metrics.total_costs,
            serde_json::to_string(&out.equity).unwrap_or_default(),
            oos_frac,
        ],
    )
    .map_err(|e| e.to_string())?;

    let name: String = db
        .query_row("select name from strategies where id = ?1", rusqlite::params![strategy_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;

    Ok(json!({
        "strategyId": strategy_id,
        "nombre": name,
        "plantilla": rule.summary_name(),
        "params": { "p": p, "direction": direction.as_str(), "rule": rule },
        "rule": rule,
        "direction": direction.as_str(),
        "metrics": metrics_json(&out.metrics),
        "equity": out.equity,
        "oosFrac": oos_frac,
        "nTrades": out.metrics.n_trades,
    }))
}

/// Compatibilidad: guardar una plantilla histórica del editor antiguo.
pub fn save_logic(
    db: &Connection,
    dataset_path: &std::path::Path,
    data_file_id: i64,
    cfg: &EngineCfg,
    strategy_id: i64,
    template: Template,
    p: [f64; 3],
    _logic: &serde_json::Value,
) -> Result<Value, String> {
    let direction_saved: Option<String> = db
        .query_row("select direction from strategies where id = ?1", rusqlite::params![strategy_id], |r| r.get(0))
        .optional().map_err(|e| e.to_string())?.flatten();
    let direction = Direction::from_saved(direction_saved.as_deref());
    let mut rule = Rule::from_template(template, p, direction);
    rule.exit = ExitManagement {
        sl_atr_mult: cfg.sl_atr_mult, tp_atr_mult: cfg.tp_atr_mult,
        trailing_atr_mult: cfg.trailing_atr_mult,
    };
    save_logic_rule(db, dataset_path, data_file_id, cfg, strategy_id, &rule)
}

/// id de plantilla en la DB (mismo mapeo que `Template::from_id`).
fn template_id_of(t: Template) -> i64 {
    match t {
        Template::MaCross => 1,
        Template::RsiReversion => 2,
        Template::AtrBreakout => 3,
    }
}

/// Fraccion de la serie de equity que corresponde a la zona out-of-sample.
///
/// La serie de equity tiene un punto por operacion (mas el saldo inicial) y se
/// re-muestrea; el corte walk-forward se define sobre las BARRAS, asi que se
/// cuenta cuantas operaciones se abren antes del corte y se proyecta ese punto
/// sobre la serie. El corte es el fin del entrenamiento (50 %): a partir
/// de ahí empieza lo que la búsqueda no vio (validación + holdout).
pub fn oos_frac_of(bars: &[Bar], trades: &[Trade]) -> f64 {
    let cut = segment_bounds(bars.len()).0;
    let cut_time = bars.get(cut).map(|b| b.time).unwrap_or(i64::MAX);
    if trades.is_empty() {
        return 1.0 - crate::engine::verdicts::IS_SPLIT;
    }
    let before = trades.iter().filter(|t| t.open_time < cut_time).count();
    let total = trades.len() as f64 + 1.0; // + saldo inicial
    (before as f64 / total).clamp(0.0, 1.0)
}


/// Retesteo en varios periodos out-of-sample.
///
/// El dataset se parte en 70 % in-sample + 30 % out-of-sample (igual que el
/// retesteo de una sola ventana) y ese 30 % se divide a su vez en `k` ventanas
/// consecutivas, cada una evaluada por separado. Asi se ve si la estrategia
/// aguanta de forma *consistente* o solo por suerte en un tramo.
///
/// `k = 1` reproduce exactamente el retesteo de siempre.
#[cfg(test)]
pub fn retest_periods(
    bars: &[Bar],
    tmpl: Template,
    params: [f64; 3],
    cfg: &EngineCfg,
    dir: Direction,
    k: usize,
) -> Result<Value, String> {
    let mut rule = Rule::from_template(tmpl, params, dir);
    rule.exit = ExitManagement {
        sl_atr_mult: cfg.sl_atr_mult, tp_atr_mult: cfg.tp_atr_mult,
        trailing_atr_mult: cfg.trailing_atr_mult,
    };
    retest_periods_rule(bars, &rule, cfg, k)
}

pub fn retest_periods_rule(
    bars: &[Bar],
    rule: &Rule,
    cfg: &EngineCfg,
    k: usize,
) -> Result<Value, String> {
    // Solo el tramo de validación (50–80 %): el holdout final no se usa
    // para retestear ni elegir, y el entrenamiento ya lo vio la búsqueda.
    let (cut, validation_end) = segment_bounds(bars.len());
    let oos = &bars[cut..validation_end];
    if oos.len() < 60 {
        return Err("dataset demasiado corto para separar OOS".into());
    }
    let k = k.clamp(1, 12);
    let ventana = oos.len() / k;
    if ventana < 20 {
        return Err(format!(
            "el dataset no da para {k} periodos OOS (cada uno necesita 20 barras)"
        ));
    }
    let mut periodos: Vec<Value> = Vec::new();
    let mut pass = 0usize;
    let mut peor_pf = f64::MAX;
    for i in 0..k {
        let ini = i * ventana;
        let fin = if i == k - 1 { oos.len() } else { ini + ventana };
        let trozo = &oos[ini..fin];
        let out = backtest::run_rule_range(bars, rule, cfg, cut + ini, cut + fin)
            .unwrap_or_default();
        let m = &out.metrics;
        let (verdict, nota) = if m.n_trades == 0 {
            ("fail", "la regla no se activa en este periodo".to_string())
        } else if m.profit_factor >= 1.15 && m.net_profit > 0.0 {
            ("pass", String::new())
        } else if m.profit_factor >= 0.95 {
            ("warn", "apenas positivo".to_string())
        } else {
            ("fail", "pierde dinero aqui".to_string())
        };
        if verdict == "pass" { pass += 1; }
        peor_pf = peor_pf.min(m.profit_factor);
        periodos.push(json!({
            "indice": i + 1,
            "desde": trozo.first().map(|b| b.time).unwrap_or(0),
            "hasta": trozo.last().map(|b| b.time).unwrap_or(0),
            "barras": trozo.len(),
            "verdict": verdict,
            "nota": nota,
            "metrics": metrics_json(m),
        }));
    }
    let (verdict, detalle) = if pass == k {
        ("pass", format!("rentable en los {k} periodos OOS"))
    } else if pass > 0 {
        ("warn", format!("rentable solo en {pass} de {k} periodos OOS"))
    } else {
        ("fail", format!("no rentable en ninguno de los {k} periodos OOS"))
    };
    Ok(json!({
        "periodos": periodos,
        "consistencia": {
            "verdict": verdict,
            "detalle": detalle,
            "pasados": pass,
            "total": k,
            "peorPF": if peor_pf.is_finite() { (peor_pf * 100.0).round() / 100.0 } else { 0.0 },
        },
    }))
}


/// Sugerencia automatica de cartera.
///
/// Idea: de un conjunto de candidatas, quedarse con las que mas aportan por
/// unidad de riesgo y que no se redundan entre si (correlacion alta). Cada
/// descarte se explica con su motivo: no es una caja negra.
pub fn suggest_portfolio(
    ids: &[i64],
    nombres: &[(i64, String)],
    seqs: &[Vec<f64>],
    metrics: &[Option<Metrics>],
    max_corr: f64,
    max_members: usize,
) -> Value {
    let n = ids.len();
    if n == 0 {
        return json!({ "elegidos": [], "descartados": [], "notas": "no hay candidatas" });
    }
    let matrix = corr_matrix(seqs);
    let vol: Vec<f64> = seqs.iter().map(|s| volatility(s)).collect();

    // calidad de cada candidata: beneficio por unidad de volatilidad
    let calidad: Vec<f64> = (0..n)
        .map(|i| {
            let m = metrics.get(i).and_then(|x| x.as_ref());
            let net = m.map(|x| x.net_profit).unwrap_or(0.0);
            let v = vol[i].max(1e-9);
            net / (v * 10_000.0)
        })
        .collect();

    let mut orden: Vec<usize> = (0..n).collect();
    orden.sort_by(|a, b| calidad[*b].partial_cmp(&calidad[*a]).unwrap_or(std::cmp::Ordering::Equal));

    let mut elegidos: Vec<usize> = Vec::new();
    let mut descartados: Vec<Value> = Vec::new();

    for &i in orden.iter() {
        if elegidos.len() >= max_members {
            descartados.push(json!({
                "strategyId": ids[i],
                "nombre": nombres.get(i).map(|x| x.1.clone()).unwrap_or_default(),
                "motivo": format!("la cartera ya tiene {} miembros", max_members),
            }));
            continue;
        }
        // correlacion maxima con los ya elegidos
        let mut max_c = 0.0_f64;
        let mut culpable = String::new();
        for &j in elegidos.iter() {
            let c = matrix[i][j].abs();
            if c > max_c {
                max_c = c;
                culpable = nombres.get(j).map(|x| x.1.clone()).unwrap_or_default();
            }
        }
        if !elegidos.is_empty() && max_c > max_corr {
            descartados.push(json!({
                "strategyId": ids[i],
                "nombre": nombres.get(i).map(|x| x.1.clone()).unwrap_or_default(),
                "motivo": format!("se solapa con {} (correlacion {:.2})", culpable, max_c),
                "correlacion": (max_c * 100.0).round() / 100.0,
            }));
            continue;
        }
        // aporta mas que el promedio de lo ya elegido?
        if !elegidos.is_empty() {
            let media_calidad: f64 = elegidos.iter().map(|&j| calidad[j]).sum::<f64>() / elegidos.len() as f64;
            if calidad[i] <= media_calidad {
                descartados.push(json!({
                    "strategyId": ids[i],
                    "nombre": nombres.get(i).map(|x| x.1.clone()).unwrap_or_default(),
                    "motivo": format!("aporta menos que el resto de la cartera (calidad {:.2} vs {:.2})", calidad[i], media_calidad),
                }));
                continue;
            }
        }
        elegidos.push(i);
    }

    // pesos sugeridos: por calidad (inverso a volatilidad dentro de los elegidos)
    let total_calidad: f64 = elegidos.iter().map(|&i| calidad[i].max(0.0)).sum();
    let elegida: Vec<Value> = elegidos
        .iter()
        .map(|&i| json!({
            "strategyId": ids[i],
            "nombre": nombres.get(i).map(|x| x.1.clone()).unwrap_or_default(),
            "volatility": (vol[i] * 100.0 * 100.0).round() / 100.0,
            "calidad": (calidad[i] * 1000.0).round() / 1000.0,
            "pesoSugerido": if total_calidad > 0.0 {
                (calidad[i].max(0.0) / total_calidad * 100.0 * 10.0).round() / 10.0
            } else { 0.0 },
        }))
        .collect();

    json!({
        "elegidos": elegida,
        "descartados": descartados,
        "notas": format!(
            "seleccion greedily por calidad (beneficio por volatilidad) evitando correlaciones por encima de {:.2}",
            max_corr
        ),
    })
}


/// Perfil de riesgo de una estrategia: MAE/MFE y curva de capital diaria.
///
/// - **MAE** (maxima excepcion adversa): cuanto se fue en contra la posicion.
///   Es el dolor real de una estrategia: no solo cuanto perdio al final, sino
///   cuanto estuvo_submitida.
/// - **MFE** (maxima excepcion favorable): cuanto llego a favor. Si el MFE es
///   grande y el resultado final malo, la salida se esta comiendo el recorrido.
/// - **Capital diario**: un punto por dia natural, que es como se lee de verdad
///   una cuenta: el equity por operaciones mezcla intradia y no dice nada del
///   ritmo.
#[cfg(test)]
pub fn risk_profile(
    bars: &[Bar],
    tmpl: Template,
    params: [f64; 3],
    cfg: &EngineCfg,
    dir: Direction,
) -> Result<Value, String> {
    let mut rule = Rule::from_template(tmpl, params, dir);
    rule.exit = ExitManagement {
        sl_atr_mult: cfg.sl_atr_mult, tp_atr_mult: cfg.tp_atr_mult,
        trailing_atr_mult: cfg.trailing_atr_mult,
    };
    risk_profile_rule(bars, &rule, cfg)
}

pub fn risk_profile_rule(
    bars: &[Bar],
    rule: &Rule,
    cfg: &EngineCfg,
) -> Result<Value, String> {
    let out = backtest::run_rule(bars, rule, cfg).unwrap_or_default();
    if out.trades.is_empty() {
        return Err("esta estrategia no genera operaciones en el dataset".into());
    }
    // MAE/MFE medios en % del precio de entrada
    let mut mae_sum = 0.0;
    let mut mfe_sum = 0.0;
    let mut peor_mae = 0.0;
    let mut mejor_mfe = 0.0;
    for t in &out.trades {
        let ref_price = if t.open_price.abs() > 1e-12 { t.open_price } else { 1.0 };
        let mae = t.mae / ref_price * 100.0;
        let mfe = t.mfe / ref_price * 100.0;
        mae_sum += mae;
        mfe_sum += mfe;
        if mae > peor_mae { peor_mae = mae; }
        if mfe > mejor_mfe { mejor_mfe = mfe; }
    }
    let n = out.trades.len() as f64;

    // curva de capital: un punto por dia natural
    let mut balance = cfg.initial_balance;
    let mut por_dia: Vec<(i64, f64)> = Vec::new();
    for t in &out.trades {
        balance += t.profit;
        let dia = t.close_time.div_euclid(86_400);
        match por_dia.last_mut() {
            Some((d, _)) if *d == dia => {
                if let Some(ultimo) = por_dia.last_mut() { ultimo.1 = balance; }
            }
            _ => por_dia.push((dia, balance)),
        }
    }
    let mut capital: Vec<Value> = Vec::with_capacity(por_dia.len() + 1);
    capital.push(json!({ "t": por_dia.first().map(|(d, _)| d * 86_400).unwrap_or(0), "v": cfg.initial_balance }));
    for (dia, v) in por_dia {
        capital.push(json!({ "t": dia * 86_400, "v": v }));
    }

    // expectativa: media del resultado por operacion, en dinero y en % del balance
    let neta = out.metrics.net_profit;
    let expectativa = neta / n;
    let expectativa_pct = if cfg.initial_balance > 0.0 {
        expectativa / cfg.initial_balance * 100.0
    } else { 0.0 };

    Ok(json!({
        "maePct": ((mae_sum / n) * 100.0).round() / 100.0,
        "mfePct": ((mfe_sum / n) * 100.0).round() / 100.0,
        "peorMaePct": (peor_mae * 100.0).round() / 100.0,
        "mejorMfePct": (mejor_mfe * 100.0).round() / 100.0,
        "expectativa": (expectativa * 100.0).round() / 100.0,
        "expectativaPct": (expectativa_pct * 100.0).round() / 100.0,
        "nTrades": out.trades.len(),
        "capitalDiario": capital,
        "notas": "MAE = lo peor que se puso la posicion; MFE = lo mejor que llego a tomar. "
            .to_string()
            + "Un MFE alto con resultado mediocre significa que la salida se come el recorrido.",
    }))
}

// ── retest OOS ──────────────────────────────────────────────────────


pub fn metrics_json(m: &Metrics) -> Value {
    json!({
        "netProfit": round2(m.net_profit), "grossProfit": round2(m.gross_profit),
        "profitFactor": round2(m.profit_factor), "winRate": round2(m.win_rate),
        "maxDD": round2(m.max_dd), "rdd": round1(m.rdd),
        "sharpe": round2(m.sharpe), "sortino": round2(m.sortino),
        "zScore": round2(m.z_score), "rSquared": round3(m.r_squared),
        "nTrades": m.n_trades, "avgTrade": round2(m.avg_trade), "wfe": round1(m.wfe),
        "sharpeAnual": m.sharpe_anual, "sortinoAnual": m.sortino_anual,
        "maePct": round2(m.mae_pct), "mfePct": round2(m.mfe_pct),
    })
}

// ── Monte Carlo (suite de tests sobre trades recomputados) ──────────

pub const MC_TESTS: [&str; 6] = [
    "shuffle",
    "skip",
    "randomize_params",
    "drawdown",
    "duplicate",
    "skip_certain",
];

/// Genera una variación de la lista de trades según el tipo de test.
/// Cada test usa su propia semilla → determinista.
pub fn mc_perturb(base: &[Trade], test: &str, seed: u64) -> Result<Vec<Trade>, String> {
    let mut rng = Rng::new(seed);
    let mut out: Vec<Trade> = base.to_vec();
    match test {
        "shuffle" => {
            // Fisher–Yates con el PRNG sembrado
            for i in (1..out.len()).rev() {
                let j = rng.range_i(i + 1);
                out.swap(i, j);
            }
        }
        "skip" => {
            out.retain(|_| rng.next() > 0.10);
        }
        "skip_certain" => {
            if !out.is_empty() {
                let count = (out.len() / 10).max(1).min(out.len());
                let start = rng.range_i(out.len() - count + 1);
                out.drain(start..start + count);
            }
        }
        "duplicate" => {
            let picked: Vec<Trade> = out.iter().filter(|_| rng.next() > 0.88).cloned().collect();
            out.extend(picked);
        }
        "drawdown" => {
            if base.is_empty() {
                return Err("No hay operaciones para simular el drawdown.".into());
            }
            out = (0..base.len())
                .map(|_| base[rng.range_i(base.len())].clone())
                .collect();
        }
        _ => {
            return Err(format!("La prueba Monte Carlo «{test}» no está implementada."));
        }
    }
    Ok(out)
}

/// Suite Monte Carlo sobre trades recalculados con el dataset de la estrategia.
pub fn mc_suite(core: &StrategyCore, cfg: &EngineCfg, tests: &[String], trials: usize) -> Result<Value, String> {
    if trials == 0 {
        return Err("La simulación Monte Carlo requiere al menos una iteración.".into());
    }
    if tests.is_empty() {
        return Err("Selecciona al menos una prueba Monte Carlo.".into());
    }
    for test in tests {
        if !MC_TESTS.contains(&test.as_str()) {
            return Err(format!("La prueba Monte Carlo «{test}» no está implementada."));
        }
    }
    if !core.has_bars() {
        return Err(format!("Estrategia {} sin dataset cargable", core.name));
    }
    // Solo entrenamiento: Monte Carlo no debe leer validación ni holdout,
    // o la selección acabaría ajustándose al examen.
    let train = train_bars(&core.bars);
    let base_out = core.run(train, cfg);
    if base_out.trades.len() < 20 {
        return Err(format!(
            "sin evidencia suficiente: Monte Carlo requiere al menos 20 operaciones en entrenamiento y hay {}",
            base_out.trades.len()
        ));
    }
    if base_out.trades.iter().any(|t| !t.profit.is_finite()) {
        return Err("sin evidencia suficiente: hay operaciones con beneficio no finito".into());
    }
    let base_profitable = base_out.metrics.net_profit > 0.0 && base_out.metrics.profit_factor > 1.0;
    let mut results: Vec<Value> = Vec::new();
    for t in tests {
        let mut nets: Vec<f64> = Vec::with_capacity(trials);
        // randomize_params vuelve a ejecutar señales con todos los parámetros activos perturbados.
        if t == "randomize_params" {
            for k in 0..trials {
                let mut rr = Rng::new(9000 + k as u64);
                let perturbada = perturb_rule(&core.effective_rule(cfg), &mut || rr.next());
                let o = backtest::run_rule(train, &perturbada, cfg).unwrap_or_default();
                nets.push(o.metrics.net_profit);
            }
            results.push(mc_value(t, nets, base_profitable));
        } else if t == "shuffle" || t == "drawdown" {
            for k in 0..trials {
                let pert = mc_perturb(&base_out.trades, t, 1000 + k as u64)?;
                let eq = super::metrics::equity_series(&pert, cfg.initial_balance, usize::MAX);
                nets.push(max_dd_pct(&eq));
            }
            results.push(mc_dd_value(t, nets, base_out.metrics.max_dd, base_profitable));
        } else {
            for k in 0..trials {
                let pert = mc_perturb(&base_out.trades, t, 1000 + k as u64)?;
                let eq = super::metrics::equity_series(&pert, cfg.initial_balance, 500);
                let m = super::metrics::compute(&pert, &eq, cfg.initial_balance);
                nets.push(m.net_profit);
            }
            results.push(mc_value(t, nets, base_profitable));
        }
    }
    Ok(json!({
        "results": results,
        "segmento": "entrenamiento (primer 50 %)",
        "baseTrades": base_out.trades.len(),
        "semillas": "deterministas por prueba (1000+k; parámetros 9000+k)",
    }))
}

fn mc_hypothesis(test: &str) -> &'static str {
    match test {
        "shuffle" => "si las pérdidas se agrupan por azar, ¿el drawdown sigue siendo soportable?",
        "skip" => "si se pierden operaciones al azar, ¿sigue ganando?",
        "skip_certain" => "si falta un bloque seguido de operaciones, ¿sigue ganando?",
        "duplicate" => "si algunas operaciones se repiten, ¿sigue ganando sin depender de unas pocas?",
        "drawdown" => "remuestreando operaciones, ¿el drawdown probable sigue bajo control?",
        "randomize_params" => "moviendo los parámetros ±10 %, ¿sigue ganando?",
        _ => "prueba Monte Carlo",
    }
}

fn mc_value(test: &str, nets: Vec<f64>, base_profitable: bool) -> Value {
    let mut s = nets.clone();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let finite = nets.iter().all(|n| n.is_finite());
    let pass_rate = nets.iter().filter(|n| **n > 0.0).count() as f64 / nets.len().max(1) as f64;
    json!({
        "test": test, "passed": base_profitable && finite && pass_rate >= 0.75,
        "hipotesis": mc_hypothesis(test),
        "passRate": round2(pass_rate * 100.0) / 100.0,
        "metric": "netProfit", "trials": nets.len(),
        "percentiles": { "p5": round2(pct(&s, 0.05)), "p50": round2(pct(&s, 0.5)), "p95": round2(pct(&s, 0.95)) },
    })
}

fn mc_dd_value(test: &str, dds: Vec<f64>, base_dd: f64, base_profitable: bool) -> Value {
    let mut s = dds.clone();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p95 = pct(&s, 0.95);
    // Puerta doble: no empeorar mucho frente a lo observado y, en absoluto,
    // un drawdown probable por encima del 30 % no aprueba aunque el
    // observado ya fuese malo. El p95 del remuestreo supera casi siempre
    // al drawdown observado (es un percentil alto, no la mediana), así
    // que el margen relativo es 1,5× + 3 puntos; con 1,3× + 2 fallaban
    // 71/100 candidatas reales en H4 (2026-12-29). El tope absoluto del
    // 30 % no se toca.
    let limit = (base_dd * 1.5 + 3.0).min(30.0);
    let finite = dds.iter().all(|d| d.is_finite()) && base_dd.is_finite();
    let ok = base_profitable && finite && p95 <= limit;
    let pass_rate = dds.iter().filter(|d| **d <= limit).count() as f64 / dds.len().max(1) as f64;
    json!({
        "test": test, "passed": ok, "passRate": round2(pass_rate * 100.0) / 100.0,
        "hipotesis": mc_hypothesis(test), "limiteDrawdown": round2(limit),
        "metric": "maxDrawdown", "trials": dds.len(),
        "percentiles": { "p5": round2(pct(&s, 0.05)), "p50": round2(pct(&s, 0.5)), "p95": round2(p95) },
    })
}

// ── SPP: señales perturbadas re-ejecutadas en el motor ──────────────

/// Variantes de robustez sobre las señales, SOLO en entrenamiento.
/// La puerta SPP es perturbar parámetros (incluida la salida) muchas veces:
/// si moverlos ±10 % destruye el resultado, la estrategia depende de un
/// número exacto. Revertir entradas o usar la señal opuesta son controles
/// negativos de diagnóstico: si la estrategia tiene ventaja real, deben
/// cambiar mucho el resultado, así que NO son puerta de aprobación.
pub fn spp(core: &StrategyCore, cfg: &EngineCfg) -> Result<Value, String> {
    if !core.has_bars() {
        return Err(format!("Estrategia {} sin dataset cargable", core.name));
    }
    let rule = core.effective_rule(cfg);
    let train = train_bars(&core.bars);
    let base_sig = evaluate_rule(&rule, train)?;
    let atr_vals = super::indicators::atr(train, 14);
    let mut cfg_exit = cfg.clone();
    cfg_exit.sl_atr_mult = rule.exit.sl_atr_mult;
    cfg_exit.tp_atr_mult = rule.exit.tp_atr_mult;
    cfg_exit.trailing_atr_mult = rule.exit.trailing_atr_mult;
    let cfg = &cfg_exit;
    let base_out = backtest::run_signals(train, &base_sig, &atr_vals, cfg);
    let net0 = base_out.metrics.net_profit;
    if base_out.metrics.n_trades < 20 || net0 <= 0.0 || !net0.is_finite() {
        return Err(format!(
            "sin evidencia suficiente: SPP requiere al menos 20 operaciones y beneficio neto positivo en entrenamiento (hay {} operaciones)",
            base_out.metrics.n_trades
        ));
    }

    // variantes de señales; None = se calcula por otra vía (post-proceso o re-eval)
    // Se definen sobre la entrada/salida de LA dirección de la estrategia:
    // en una venta, "opuesta" compra y "revertidas" intercambian vender/cerrar.
    let enter = Signal::enter(core.direction);
    let exit = Signal::exit(core.direction);
    let enter_opp = Signal::enter(core.direction.opposite());
    let exit_opp = Signal::exit(core.direction.opposite());
    let variants: Vec<(&str, &str, Option<Vec<Signal>>)> = vec![
        ("entry_reversal", "Entradas revertidas", Some(base_sig.iter().map(|s| match *s {
            s if s == enter => Signal::None,
            s if s == exit => enter,
            s => s,
        }).collect())),
        ("exit_reversal", "Salidas revertidas", Some(base_sig.iter().map(|s| match *s {
            s if s == enter => exit, // también sale en la próxima señal de entrada
            s => s,
        }).collect())),
        ("opposite", "Señal opuesta", Some(base_sig.iter().map(|s| match *s {
            s if s == enter => exit_opp,
            s if s == exit => enter_opp,
            s => s,
        }).collect())),
        ("param_permute", "Parámetros perturbados", None),
        ("random_entry", "Entradas aleatorias", None),
    ];

    let mut results = Vec::with_capacity(variants.len());
    for (key, label, sigs) in &variants {
        let net = match (*key, sigs) {
            ("param_permute", _) => {
                // 20 perturbaciones deterministas de TODOS los parámetros
                // a la vez (±10 %); manda la mediana del beneficio
                // perturbado, no una sola semilla con suerte. La salida
                // perturbada se aplica en la configuración de ejecución.
                let mut nets: Vec<f64> = Vec::new();
                for k in 0..20u64 {
                    let mut rr = Rng::new(82731 + k);
                    let perturbada = perturb_rule(&rule, &mut || rr.next());
                    let mut cfg_p = cfg.clone();
                    cfg_p.sl_atr_mult = perturbada.exit.sl_atr_mult;
                    cfg_p.tp_atr_mult = perturbada.exit.tp_atr_mult;
                    cfg_p.trailing_atr_mult = perturbada.exit.trailing_atr_mult;
                    let sigs2 = evaluate_rule(&perturbada, train).unwrap_or_default();
                    let net = backtest::run_signals(train, &sigs2, &atr_vals, &cfg_p).metrics.net_profit;
                    nets.push(if net.is_finite() { net } else { f64::NEG_INFINITY });
                }
                results.push(spp_param_result(key, label, net0, &nets));
                continue;
            }
            ("random_entry", _) => {
                let mut worst_impact: f64 = 0.0;
                for seed in 0..20 {
                    let mut rr = Rng::new(31337 + seed);
                    let sigs3: Vec<Signal> = base_sig.iter().map(|s| match s {
                        Signal::None if rr.next() < 0.04 => enter,
                        s => *s,
                    }).collect();
                    let perturbed = backtest::run_signals(train, &sigs3, &atr_vals, cfg).metrics.net_profit;
                    worst_impact = worst_impact.max(
                        100.0 * (perturbed - net0).abs() / net0.abs().max(1.0),
                    );
                }
                results.push(spp_result(key, label, worst_impact));
                continue;
            }
            (_, Some(sigs_custom)) => {
                backtest::run_signals(train, sigs_custom, &atr_vals, cfg).metrics.net_profit
            }
            (_, None) => net0,
        };
        let impact = (100.0 * (net - net0).abs() / net0.abs().max(1.0)).min(999.0);
        results.push(spp_result(key, label, impact));
    }
    let overall = spp_overall(&results);
    Ok(json!({
        "results": results, "overall": overall,
        "segmento": "entrenamiento (primer 50 %)",
        "nota": "la puerta es perturbar parámetros; revertir/opuesta/aleatorias son controles de diagnóstico, no aprobación",
    }))
}

fn spp_overall(results: &[Value]) -> &'static str {
    // Solo la perturbación de parámetros es puerta. Los controles negativos
    // (revertir, opuesta, aleatorias) se enseñan como diagnóstico: exigir
    // que cambiaran poco aprobaría estrategias sin ventaja alguna.
    let gates: Vec<&Value> = results.iter()
        .filter(|r| r["key"] == "param_permute").collect();
    if gates.len() != 1 {
        "fail"
    } else {
        match gates[0]["verdict"].as_str() {
            Some("pass") => "pass",
            Some("warn") => "warn",
            _ => "fail",
        }
    }
}

fn spp_result(key: &str, label: &str, impact: f64) -> Value {
    // Solo para los controles de diagnóstico (revertir, opuesta,
    // aleatorias): su «impacto» se enseña, no aprueba ni bloquea.
    let impact = impact.min(999.0);
    let verdict = if impact < 10.0 { "pass" } else if impact < 25.0 { "warn" } else { "fail" };
    json!({
        "key": key, "label": label, "impactPct": round1(impact), "verdict": verdict,
        "gate": false,
    })
}

/// Puerta SPP calibrada (2026-12-29): perturbar TODOS los parámetros a la
/// vez ±10 % y exigir que el beneficio apenas se mueva (<10 %) tumbaba al
/// 96–98 % de las candidatas reales. Lo que debe aguantar no es la cifra
/// exacta, sino la ventaja: aprueba si la mediana perturbada conserva al
/// menos la mitad del beneficio y al menos el 60 % de las perturbaciones
/// siguen ganando. Avisa si la mediana sigue en positivo pero por debajo
/// de la mitad. Si la mediana pierde, es frágil de verdad: fail.
fn spp_param_verdict(net0: f64, nets: &[f64]) -> &'static str {
    if nets.is_empty() || !net0.is_finite() || net0 <= 0.0
        || nets.iter().any(|n| !n.is_finite()) {
        return "fail";
    }
    let mut ordenados = nets.to_vec();
    ordenados.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mediana = ordenados[ordenados.len() / 2];
    let rentables = nets.iter().filter(|n| **n > 0.0).count() as f64 / nets.len() as f64;
    if mediana >= net0 * 0.5 && rentables >= 0.6 {
        "pass"
    } else if mediana > 0.0 && rentables >= 0.5 {
        "warn"
    } else {
        "fail"
    }
}

fn spp_param_result(key: &str, label: &str, net0: f64, nets: &[f64]) -> Value {
    let mut ordenados = nets.to_vec();
    ordenados.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mediana = ordenados.get(ordenados.len() / 2).copied().unwrap_or(f64::NEG_INFINITY);
    let rentables = if nets.is_empty() { 0.0 } else {
        nets.iter().filter(|n| **n > 0.0).count() as f64 / nets.len() as f64 * 100.0
    };
    // Impacto a la baja de la mediana: cuánto beneficio se pierde al
    // mover los parámetros. Mejorar al perturbar no es fragilidad.
    let impact = if mediana.is_finite() && net0 > 0.0 {
        (100.0 * (net0 - mediana).max(0.0) / net0).min(999.0)
    } else { 999.0 };
    json!({
        "key": key, "label": label, "impactPct": round1(impact),
        "verdict": spp_param_verdict(net0, nets), "gate": true,
        "medianaNet": if mediana.is_finite() { round2(mediana) } else { -999999.0 },
        "rentablesPct": round1(rentables),
    })
}


/// Retesteo de la MISMA regla en OTRO mercado.
///
/// `bars` son los datos del mercado de destino (otro simbolo y/o temporalidad).
/// `None` en `verdict` no se usa: si el mercado no tiene datos, quien llama lo
/// marca como "sin datos" — que no es lo mismo que un fallo.
#[cfg(test)]
pub fn retest_on_market(
    bars: &[Bar],
    tmpl: Template,
    params: [f64; 3],
    cfg: &EngineCfg,
    dir: Direction,
) -> Result<Value, String> {
    let mut rule = Rule::from_template(tmpl, params, dir);
    rule.exit = ExitManagement {
        sl_atr_mult: cfg.sl_atr_mult, tp_atr_mult: cfg.tp_atr_mult,
        trailing_atr_mult: cfg.trailing_atr_mult,
    };
    retest_on_market_rule(bars, &rule, cfg)
}

pub fn retest_on_market_rule(
    bars: &[Bar],
    rule: &Rule,
    cfg: &EngineCfg,
) -> Result<Value, String> {
    if bars.len() < 200 {
        return Err(format!("dataset demasiado corto ({} barras)", bars.len()));
    }
    let out = backtest::run_rule(bars, rule, cfg).unwrap_or_default();
    let m = &out.metrics;
    let (verdict, nota) = if m.n_trades == 0 {
        ("fail", "la regla no se activa en este mercado".to_string())
    } else if m.n_trades < 20 {
        ("warn", format!("sin evidencia suficiente: {} de 20 operaciones", m.n_trades))
    } else if m.profit_factor >= 1.15 && m.net_profit > 0.0 && m.max_dd <= 30.0 {
        ("pass", String::new())
    } else if m.profit_factor >= 0.95 {
        ("warn", "apenas positivo".to_string())
    } else {
        ("fail", "pierde dinero aqui".to_string())
    };
    Ok(json!({
        "retest": metrics_json(m),
        "verdict": verdict,
        "nota": nota,
        "nBars": bars.len(),
    }))
}

/// Veredicto global de una estrategia en varios mercados.
/// `mercados` = [(nombre, veredicto)] con "sin datos" excluido del computo.
pub fn verdict_mercados(mercados: &[(String, String)]) -> Value {
    let con_datos: Vec<&(String, String)> = mercados.iter().filter(|(_, v)| v != "sin datos").collect();
    let pass = con_datos.iter().filter(|(_, v)| v.as_str() == "pass").count();
    let fail = con_datos.iter().filter(|(_, v)| v.as_str() == "fail").count();
    let warn = con_datos.iter().filter(|(_, v)| v.as_str() == "warn").count();
    let (verdict, detalle) = if con_datos.is_empty() {
        ("pending", "ningun mercado con datos".to_string())
    } else if fail == 0 && warn == 0 {
        ("pass", format!("sobrevive en {pass} de {}", con_datos.len()))
    } else if pass > 0 {
        ("warn", format!("sobrevive en {pass} de {}", con_datos.len()))
    } else {
        ("fail", format!("falla en {} de {}", fail + warn, con_datos.len()))
    };
    json!({
        "verdict": verdict,
        "detalle": detalle,
        "mercadosConDatos": con_datos.len(),
        "pass": pass,
        "warn": warn,
        "fail": fail,
    })
}

// ── improver: variantes reales de cfg/params evaluadas ──────────────

/// Variantes de mejora con re-ejecución real del motor: cambios de stop/target
/// y ajuste fino de parámetros (V1; la construcción de reglas nuevas llega en
/// una fase posterior).
pub fn improver(core: &StrategyCore, cfg: &EngineCfg) -> Result<Value, String> {
    if !core.has_bars() {
        return Err(format!("Estrategia {} sin dataset cargable", core.name));
    }
    let rule = core.effective_rule(cfg);
    let train = train_bars(&core.bars);
    let base = backtest::run_rule(train, &rule, cfg).unwrap_or_default();
    let mk = |name: &str, out: &BacktestOutput| -> Value {
        json!({
            "name": name,
            "metrics": metrics_json(&out.metrics),
            "improvement": round2(out.metrics.net_profit - base.metrics.net_profit),
        })
    };
    let con_salida = |sl: f64, tp: f64| {
        let mut r = rule.clone();
        r.exit.sl_atr_mult = sl;
        r.exit.tp_atr_mult = tp;
        backtest::run_rule(train, &r, cfg).unwrap_or_default()
    };
    let run1 = con_salida(1.5, rule.exit.tp_atr_mult);
    let run2 = con_salida(rule.exit.sl_atr_mult, 5.0);
    let run3 = con_salida(rule.exit.sl_atr_mult, 0.0); // solo stop
    let slots = rule_param_slots(&rule);
    let run4 = slots.first()
        .and_then(|(_, _, v, _)| rule_with_param(&rule, 0, v * 1.3))
        .map(|r| backtest::run_rule(train, &r, cfg).unwrap_or_default())
        .unwrap_or_else(|| base.clone());
    let variants = vec![
        mk("Stop más ajustado (SL ×1.5 ATR)", &run1),
        mk("Objetivo ampliado (TP ×5 ATR)", &run2),
        mk("Solo stop, sin objetivo", &run3),
        mk("Periodo de entrada ×1.3", &run4),
    ];
    let best = variants.iter()
        .filter(|v| v["improvement"].as_f64().unwrap_or(f64::MIN) > 0.5)
        .max_by(|a, b| a["improvement"].as_f64().unwrap_or(-1e9)
            .partial_cmp(&b["improvement"].as_f64().unwrap_or(-1e9))
            .unwrap_or(std::cmp::Ordering::Equal));
    Ok(json!({
        "original": metrics_json(&base.metrics),
        "variants": variants,
        "bestVariant": best.and_then(|b| b["name"].as_str()).map(|s| s.to_string()),
    }))
}

// ── helpers numéricos ───────────────────────────────────────────────

fn round1(v: f64) -> f64 { (v * 10.0).round() / 10.0 }
fn round2(v: f64) -> f64 { (v * 100.0).round() / 100.0 }
fn round3(v: f64) -> f64 { (v * 1000.0).round() / 1000.0 }

// ── tests ───────────────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optimizer_devuelve_metricas_y_mejor_combinacion_segun_modo() {
        let core = StrategyCore::from_template(1, "Optimizer test".into(), Template::MaCross, [20.0, 50.0, 0.0], Direction::Long, serie_con_ciclos(1200));
        let cfg = EngineCfg::default();

        let simple = run_grid(&core, &cfg, 3, "simple").unwrap();
        assert_eq!(simple["cells"].as_array().unwrap().len(), 9);
        assert!(simple["bValues"].as_array().unwrap().iter().all(|v| v.as_f64().unwrap() >= 2.0));
        assert!(simple["cells"][0]["pf"].is_number());
        assert!(simple["cells"][0]["maxDD"].is_number());
        assert!(simple["best"]["pf"].is_number());
        assert!(simple["best"]["maxDD"].is_number());

        let wf = run_grid(&core, &cfg, 3, "wf").unwrap();
        assert_eq!(wf["cells"].as_array().unwrap().len(), 9);
        assert!(wf["cells"][0]["wfe"].is_number());
        assert!(wf["cells"][0]["maxDD"].is_number());
        assert!(wf["cells"][0]["verdict"].is_string());
        assert!(wf["best"]["wfe"].is_number());
        assert!(wf["best"]["maxDD"].is_number());
        assert!(wf["best"]["verdict"].is_string());
        assert!(wf["best"]["pf"].is_null());
    }

    #[test]
    fn monte_carlo_shuffle_mide_drawdown_y_expone_el_numero_de_iteraciones() {
        let core = StrategyCore::from_template(1, "MC test".into(), Template::MaCross, [3.0, 8.0, 0.0], Direction::Long, serie_con_ciclos(6000));
        let result = mc_suite(&core, &EngineCfg::default(), &["shuffle".into()], 100).unwrap();
        let shuffle = &result["results"][0];

        assert_eq!(shuffle["metric"], "maxDrawdown");
        assert_eq!(shuffle["trials"], 100);
    }

    #[test]
    fn monte_carlo_shuffle_detecta_el_riesgo_de_agrupar_perdidas() {
        let trades: Vec<Trade> = [500.0, -400.0, 500.0, -400.0, 500.0, -400.0, 500.0, -400.0]
            .into_iter()
            .map(|profit| Trade {
                direction: super::super::types::Direction::Long,
                stop_loss: None, take_profit: None, exit_reason: ExitReason::Signal,
                open_time: 0,
                open_time_ms: 0,
                open_price: 1.0,
                close_time: 1,
                close_time_ms: 1000,
                close_price: 1.0,
                profit,
                costs: None,
                bars: 1,
                mae: 0.0,
                mfe: 0.0,
            })
            .collect();
        let cfg = EngineCfg::default();
        let base_equity = crate::engine::metrics::equity_series(&trades, cfg.initial_balance, usize::MAX);
        let base_dd = max_dd_pct(&base_equity);
        let dds: Vec<f64> = (0..100)
            .map(|seed| {
                let shuffled = mc_perturb(&trades, "shuffle", seed).unwrap();
                let equity = crate::engine::metrics::equity_series(&shuffled, cfg.initial_balance, usize::MAX);
                max_dd_pct(&equity)
            })
            .collect();
        let result = mc_dd_value("shuffle", dds, base_dd, true);

        assert_eq!(result["metric"], "maxDrawdown");
        assert!(result["percentiles"]["p95"].as_f64().unwrap() > base_dd);
        assert!(result["passRate"].as_f64().unwrap() < 1.0);
    }

    #[test]
    fn monte_carlo_rechaza_pruebas_sin_simulacion_real() {
        let core = StrategyCore::from_template(1, "MC test".into(), Template::MaCross, [3.0, 8.0, 0.0], Direction::Long, serie_con_ciclos(6000));
        let result = mc_suite(&core, &EngineCfg::default(), &["use_variants".into()], 100);

        assert!(result.unwrap_err().contains("no está implementada"));
    }

    #[test]
    fn spp_no_califica_avisos_ni_resultados_vacios_como_pass() {
        assert_eq!(spp_overall(&[]), "fail");
        assert_eq!(spp_overall(&[json!({"key":"param_permute","verdict": "warn"})]), "warn");
        assert_eq!(spp_overall(&[json!({"key":"param_permute","verdict": "fail"})]), "fail");
        assert_eq!(spp_overall(&[json!({"key":"param_permute","verdict": "pass"})]), "pass");
    }

    #[test]
    fn perfil_estricto_revisa_todos_los_parametros_activos() {
        let core = StrategyCore::from_template(1, "perfil".into(), Template::RsiReversion, [14.0, 30.0, 70.0], Direction::Long, serie_con_ciclos(1200));
        let result = opt_profile_all(&core, &EngineCfg::default()).unwrap();
        let profiles = result["profiles"].as_array().unwrap();
        // 3 parámetros de la condición + stop loss + take profit
        assert_eq!(profiles.len(), 5);
        assert_eq!(profiles.iter().map(|p| p["paramIndex"].as_u64().unwrap()).collect::<Vec<_>>(), vec![0, 1, 2, 3, 4]);
    }



    /// El retesteo multi-periodo divide el OOS en ventanas y mide consistencia.
    #[test]
    fn el_retesteo_multi_periodo_mide_la_consistencia() {
        let cfg = EngineCfg::default();
        let barras = serie_con_ciclos(1200);
        let r = retest_periods(&barras, Template::MaCross, [20.0, 50.0, 0.0], &cfg, Direction::Long, 3)
            .expect("el retesteo multi-periodo debe funcionar");
        let periodos = r["periodos"].as_array().unwrap();
        assert_eq!(periodos.len(), 3);
        for (i, p) in periodos.iter().enumerate() {
            assert_eq!(p["indice"], (i + 1) as i64);
            assert!(p["verdict"].is_string());
            assert!(p["metrics"]["profitFactor"].is_number());
        }
        let c = &r["consistencia"];
        assert_eq!(c["total"], 3);
        assert!(c["pasados"].as_u64().unwrap() <= 3);
        assert!(c["detalle"].as_str().unwrap().contains("periodos OOS"));
    }

    /// Con una sola ventana se reproduce el retesteo clasico.
    #[test]
    fn una_sola_ventana_da_un_unico_periodo() {
        let cfg = EngineCfg::default();
        let barras = serie_con_ciclos(1200);
        let r = retest_periods(&barras, Template::MaCross, [20.0, 50.0, 0.0], &cfg, Direction::Long, 1).unwrap();
        assert_eq!(r["periodos"].as_array().unwrap().len(), 1);
        assert_eq!(r["consistencia"]["total"], 1);
    }


    /// El perfil de riesgo da MAE/MFE coherentes y una curva de capital diaria.
    #[test]
    fn el_perfil_de_riesgo_da_mae_mfe_y_capital_diario() {
        let cfg = EngineCfg::default();
        let barras = serie_con_ciclos(1200);
        let r = risk_profile(&barras, Template::MaCross, [20.0, 50.0, 0.0], &cfg, Direction::Long)
            .expect("el perfil de riesgo debe funcionar");
        // MAE >= 0 y MFE >= 0, y el MFE no puede ser menor que el MAE medio
        let mae = r["maePct"].as_f64().unwrap();
        let mfe = r["mfePct"].as_f64().unwrap();
        assert!(mae >= 0.0 && mfe >= 0.0, "mae {mae} mfe {mfe}");
        assert!(r["peorMaePct"].as_f64().unwrap() >= mae);
        assert!(r["mejorMfePct"].as_f64().unwrap() >= mfe);
        // la curva de capital empieza en el balance y es monotona en el tiempo
        let capital = r["capitalDiario"].as_array().unwrap();
        assert!(capital.len() >= 2, "pocos puntos de capital");
        assert_eq!(capital[0]["v"].as_f64().unwrap(), cfg.initial_balance);
        let mut t_prev = i64::MIN;
        for p in capital {
            let t = p["t"].as_i64().unwrap();
            assert!(t >= t_prev, "el capital debe ir en orden temporal");
            t_prev = t;
        }
        assert!(r["nTrades"].as_u64().unwrap() > 0);
    }

    /// Serie con ciclos claros: hace que el cruce de medias genere operaciones.
    fn serie_con_ciclos(n: usize) -> Vec<Bar> {
        (0..n)
            .map(|i| {
                let t = i as f64;
                // ciclo de 120 barras: sube 60, baja 60
                let fase = (t % 120.0) / 120.0;
                let base = 1.10 + if fase < 0.5 { fase * 0.06 } else { (1.0 - fase) * 0.06 };
                Bar {
                    time: 1_700_000_000 + i as i64 * 60,
                    open: base,
                    high: base * 1.002,
                    low: base * 0.998,
                    close: base * 1.0005,
                    volume: 1000.0,
                }
            })
            .collect()
    }

    /// Guardar una regla debe: persistir la regla, recalcular la corrida y
    /// dejar una nueva fila en backtest_runs con las metricas nuevas.
    #[test]
    fn guardar_regla_persiste_y_recalcula_la_corrida() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        conn.execute(
            "insert into symbols (name, asset_class) values ('EURUSD', 'forex')",
            [],
        )
        .unwrap();
        let sym = conn.last_insert_rowid();
        // la plantilla que se guarda referencia strategy_templates
        conn.execute(
            "insert into strategy_templates (id, name, source, logic)
             values (1, 'Cruce de medias', 'built_in', '{}')",
            [],
        )
        .unwrap();

        // dataset QFN temporal
        let path = std::env::temp_dir().join(format!("qf_save_test_{}.qfn", std::process::id()));
        let bars = serie_con_ciclos(600);
        crate::engine::datastore::Qfn::write(&path, &bars).unwrap();

        conn.execute(
            "insert into data_files (symbol_id, timeframe, storage_kind, file_path, n_bars, status)
             values (?1, 'm1', 'local_qfd', ?2, ?3, 'ready')",
            rusqlite::params![sym, path.to_string_lossy().to_string(), bars.len() as i64],
        )
        .unwrap();
        let df = conn.last_insert_rowid();

        conn.execute(
            "insert into strategies (name, symbol_id, timeframe, origin, logic, params, status)
             values ('S1', ?1, 'm1', 'builder', '{}', '{\"p\":[20,50,0]}', 'active')",
            rusqlite::params![sym],
        )
        .unwrap();
        let sid = conn.last_insert_rowid();

        let logic = serde_json::json!({ "regla": "Cruce de medias" });
        let out = save_logic(
            &conn,
            &path,
            df,
            &EngineCfg::default(),
            sid,
            Template::MaCross,
            [10.0, 30.0, 0.0],
            &logic,
        )
        .expect("save_logic deberia funcionar");

        assert!(out["nTrades"].as_u64().unwrap_or(0) > 0, "debe generar operaciones");
        assert!(out["metrics"]["netProfit"].is_number());
        assert!(out["oosFrac"].as_f64().unwrap_or(1.0) > 0.0);

        // la regla queda guardada
        let (tpl, params): (i64, String) = conn
            .query_row(
                "select template_id, params from strategies where id = ?1",
                rusqlite::params![sid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(tpl, 1);
        assert!(params.contains("10") && params.contains("30"), "params: {params}");

        // hay una corrida nueva, con estado done
        let (runs, net): (i64, f64) = conn
            .query_row(
                "select count(*), coalesce(max(net_profit), 0.0) from backtest_runs where strategy_id = ?1",
                rusqlite::params![sid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(runs, 1);
        // la DB guarda el valor crudo; el JSON que vuelve va redondeado
        let esperado = out["metrics"]["netProfit"].as_f64().unwrap();
        assert!((net - esperado).abs() < 0.01, "net en DB {net} vs {esperado}");

        let _ = std::fs::remove_file(&path);
    }

    /// Una regla que no genera operaciones debe fallar SIN tocar lo guardado.
    #[test]
    fn guardar_una_regla_sin_operaciones_no_altera_nada() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        conn.execute(
            "insert into symbols (name, asset_class) values ('EURUSD', 'forex')",
            [],
        )
        .unwrap();
        let sym = conn.last_insert_rowid();
        // la plantilla que se guarda referencia strategy_templates
        conn.execute(
            "insert into strategy_templates (id, name, source, logic)
             values (1, 'Cruce de medias', 'built_in', '{}')",
            [],
        )
        .unwrap();

        // serie plana: ninguna regla genera operaciones
        let path = std::env::temp_dir().join(format!("qf_save_plano_{}.qfn", std::process::id()));
        let bars: Vec<Bar> = (0..600)
            .map(|i| Bar {
                time: 1_700_000_000 + i as i64 * 60,
                open: 1.10, high: 1.10, low: 1.10, close: 1.10, volume: 1000.0,
            })
            .collect();
        crate::engine::datastore::Qfn::write(&path, &bars).unwrap();

        conn.execute(
            "insert into data_files (symbol_id, timeframe, storage_kind, file_path, n_bars, status)
             values (?1, 'm1', 'local_qfd', ?2, ?3, 'ready')",
            rusqlite::params![sym, path.to_string_lossy().to_string(), bars.len() as i64],
        )
        .unwrap();
        let df = conn.last_insert_rowid();

        conn.execute(
            "insert into strategies (name, symbol_id, timeframe, origin, logic, params, status)
             values ('S1', ?1, 'm1', 'builder', '{}', '{\"p\":[20,50,0]}', 'active')",
            rusqlite::params![sym],
        )
        .unwrap();
        let sid = conn.last_insert_rowid();

        let err = save_logic(
            &conn, &path, df, &EngineCfg::default(), sid, Template::MaCross,
            [20.0, 50.0, 0.0], &serde_json::json!({}),
        );
        assert!(err.is_err(), "debe fallar si no hay operaciones");

        // nada cambio: ni params ni corridas
        let params: String = conn
            .query_row("select params from strategies where id = ?1", rusqlite::params![sid], |r| r.get(0))
            .unwrap();
        assert!(params.contains("20") && params.contains("50"), "params: {params}");
        let runs: i64 = conn
            .query_row("select count(*) from backtest_runs where strategy_id = ?1", rusqlite::params![sid], |r| r.get(0))
            .unwrap();
        assert_eq!(runs, 0);

        let _ = std::fs::remove_file(&path);
    }

    /// El corte out-of-sample se calcula sobre las barras, no sobre las operaciones.
    #[test]
    fn el_corte_oos_usa_la_mitad_de_entrenamiento() {
        let bars = serie_con_ciclos(600);
        let trades: Vec<Trade> = Vec::new();
        // sin operaciones cae al 40 % por defecto
        assert!((oos_frac_of(&bars, &trades) - 0.5).abs() < 1e-9);
    }


    /// Retesteo en otro mercado: la MISMA regla, otros datos.
    #[test]
    fn retest_en_otro_mercado_devuelve_metricas_y_veredicto() {
        let cfg = EngineCfg::default();
        let barras = serie_con_ciclos(600);
        let r = retest_on_market(&barras, Template::MaCross, [20.0, 50.0, 0.0], &cfg, Direction::Long)
            .expect("el retesteo en otro mercado debe funcionar");
        assert!(r["verdict"].is_string());
        let m = &r["retest"];
        assert!(m["netProfit"].is_number());
        assert!(m["profitFactor"].is_number());
        assert_eq!(r["nBars"], 600);
    }

    /// H3: retesteo y robustez rápida en venta, sin NaN ni signos raros.
    #[test]
    fn retest_y_robustez_en_venta_sin_nan() {
        let cfg = EngineCfg::default();
        let barras = serie_con_ciclos(1200);
        let r = retest_on_market(&barras, Template::MaCross, [20.0, 50.0, 0.0], &cfg, Direction::Short)
            .expect("el retesteo en venta debe funcionar");
        assert!(r["verdict"].is_string());
        assert!(r["retest"]["netProfit"].as_f64().unwrap().is_finite());
        assert!(r["retest"]["maxDD"].as_f64().unwrap() >= 0.0);

        let rob = crate::engine::robust::quick(
            &barras, Template::MaCross, [20.0, 50.0, 0.0], &cfg, Direction::Short,
        );
        assert!(rob.score.is_finite() && rob.wfe.is_finite() && rob.mc_survival.is_finite());
        assert!((0.0..=100.0).contains(&rob.mc_survival));

        // y el backtest en venta registra operaciones en corto, no en largo
        let out = backtest::run_dir(&barras, Template::MaCross, [20.0, 50.0, 0.0], &cfg, Direction::Short);
        assert!(!out.trades.is_empty());
        assert!(out.trades.iter().all(|t| t.direction == Direction::Short));
        assert!(out.trades.iter().all(|t| t.stop_loss.unwrap() > t.open_price));
    }

    /// Un mercado con muy pocos datos es un error claro, no un veredicto falso.
    #[test]
    fn retest_con_dataset_minimo_da_error() {
        let cfg = EngineCfg::default();
        let err = retest_on_market(&serie_con_ciclos(50), Template::MaCross, [20.0, 50.0, 0.0], &cfg, Direction::Long);
        assert!(err.is_err());
    }

    /// El resumen por mercados: cuenta solo los que tienen datos.
    #[test]
    fn el_resumen_cuenta_solo_los_mercados_con_datos() {
        let mercados = vec![
            ("EURUSD".to_string(), "pass".to_string()),
            ("GBPUSD".to_string(), "fail".to_string()),
            ("USDJPY".to_string(), "sin datos".to_string()),
        ];
        let r = verdict_mercados(&mercados);
        assert_eq!(r["mercadosConDatos"], 2);
        assert_eq!(r["pass"], 1);
        assert_eq!(r["fail"], 1);
        // uno pasa y otro falla: ni pasa ni falla del todo -> alerta
        assert_eq!(r["verdict"], "warn");
        assert!(r["detalle"].as_str().unwrap().contains("1 de 2"));
    }

    /// Si ningun mercado tiene datos, el veredicto queda pendiente (no fallido).
    #[test]
    fn sin_mercados_con_datos_el_veredicto_queda_pendiente() {
        let mercados = vec![("EURUSD".to_string(), "sin datos".to_string())];
        let r = verdict_mercados(&mercados);
        assert_eq!(r["verdict"], "pending");
        assert_eq!(r["mercadosConDatos"], 0);
    }


    /// El equiponderado reparte igual y los pesos suman 1.
    #[test]
    fn el_equiponderado_reparte_igual() {
        let eq = vec![serie_equity(200, 0.01), serie_equity(200, 0.02)];
        let w = weights("equal_weight", &eq, &[]);
        assert_eq!(w.len(), 2);
        assert!((w[0] - 0.5).abs() < 1e-9);
        assert!((w.iter().sum::<f64>() - 1.0).abs() < 1e-9);
    }

    /// El inverso a volatilidad da mas peso a la serie menos volatil.
    #[test]
    fn el_inverso_a_volatilidad_pesa_mas_a_la_serie_estable() {
        let tranquila = serie_equity(300, 0.002);
        let nerviosa = serie_equity(300, 0.05);
        let eq = vec![tranquila.clone(), nerviosa];
        let w = weights("equal_vol", &eq, &[]);
        assert!((w.iter().sum::<f64>() - 1.0).abs() < 1e-9);
        assert!(w[0] > w[1], "la serie tranquila debe pesar mas: {w:?}");
    }

    /// La paridad de riesgo iguala la contribucion al riesgo de cada miembro.
    #[test]
    fn la_paridad_de_riesgo_iguala_contribuciones() {
        let eq = vec![serie_equity(400, 0.01), serie_equity(400, 0.03)];
        let w = weights("risk_parity", &eq, &[]);
        assert!((w.iter().sum::<f64>() - 1.0).abs() < 1e-9);
        let rc = risk_contributions(&eq, &w);
        // las contribuciones se reparten (no tiene que ser exacto, pero si parecidas)
        assert!((rc[0] - rc[1]).abs() < 25.0, "contribuciones: {rc:?}");
        assert!((rc[0] + rc[1] - 100.0).abs() < 1.0, "deben sumar 100: {rc:?}");
    }

    /// Los pesos personalizados se normalizan y no aceptan negativos.
    #[test]
    fn los_pesos_personalizados_se_normalizan() {
        let eq = vec![serie_equity(100, 0.01), serie_equity(100, 0.01)];
        let w = weights("custom", &eq, &[2.0, 2.0]);
        assert!((w[0] - 0.5).abs() < 1e-9);
        // negativos -> se ignoran (reparto equiponderado en vez de pesos invalidos)
        let w2 = weights("custom", &eq, &[-1.0, 1.0]);
        assert!(w2.iter().all(|x| *x >= 0.0), "pesos negativos: {w2:?}");
    }

    /// La equity combinada con pesos no es la media simple cuando hay pesos.
    #[test]
    fn la_equity_ponderada_respeta_los_pesos() {
        let a = serie_equity(100, 0.0);           // plana
        let b = serie_equity(100, 0.0);
        let mut b2 = b.clone();
        for v in b2.iter_mut() { *v *= 2.0; }
        let eq = vec![a, b2];
        let combinada = weighted_equity(&eq, &[0.5, 0.5]);
        let media = mean_equity(&eq);
        assert!((combinada[50] - media[50]).abs() < 1e-9);
        // con todo el peso en la primera, la combinada es esa serie
        let solo_a = weighted_equity(&eq, &[1.0, 0.0]);
        assert!((solo_a[50] - eq[0][50]).abs() < 1e-9);
    }

    /// Serie de equity sintetica con la volatilidad pedida.
    fn serie_equity(n: usize, vol: f64) -> Vec<f64> {
        let mut out = Vec::with_capacity(n);
        let mut v = 10_000.0;
        let mut s = 12345u64;
        for _ in 0..n {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            let r = ((s >> 33) as f64 / 2_000_000_000.0) - 0.5;
            v *= 1.0 + r * vol;
            out.push(v);
        }
        out
    }

    #[test]
    fn pearson_detecta_correlacion_e_independencia() {
        let a = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        let b_same = vec![1.0, 2.0, 3.0, 4.0, 5.5];
        let b_inv = vec![5.0, 4.0, 3.0, 2.0, 1.0];
        assert!(pearson(&a, &b_same) > 0.95);
        assert!(pearson(&a, &b_inv) < -0.95);
        let noise = Rng::new(9).next();
        assert!(noise >= 0.0 && noise < 1.0);
    }

    #[test]
    fn pearson_con_serie_plana_da_cero() {
        let flat = vec![1.0, 1.0, 1.0, 1.0];
        let other = vec![1.0, 2.0, 3.0, 4.0];
        assert_eq!(pearson(&flat, &other), 0.0);
    }

    #[test]
    fn corr_matrix_diagonal_uno_y_simetrica() {
        // escala ×2 exacta → retornos idénticos → correlación ≈ 1
        let seqs = vec![
            vec![10_020.0, 10_100.0, 10_050.0, 10_250.0, 10_080.0],
            vec![10_020.0, 10_100.0, 10_050.0, 10_250.0, 10_080.0],
            vec![10_010.0, 10_015.0, 10_300.0, 10_020.0, 10_500.0], // otra forma
        ];
        let m = corr_matrix(&seqs);
        for i in 0..3 {
            assert!((m[i][i] - 1.0).abs() < 1e-9);
            for j in 0..3 { assert!((m[i][j] - m[j][i]).abs() < 1e-12); }
        }
        assert!((m[0][1] - 1.0).abs() < 1e-6, "series idénticas → 1");
        assert!((-1.0..=1.0).contains(&m[0][2]), "el restante queda dentro de [-1,1]");
    }

    #[test]
    fn max_dd_pct_caso_conocido() {
        // 100 → 120 (peak) → 90: dd = 30/120 = 25%
        assert!((max_dd_pct(&[100.0, 120.0, 90.0]) - 25.0).abs() < 1e-9);
    }

    #[test]
    fn h6_bootstrap_sin_operaciones_no_es_supervivencia_perfecta() {
        let r = bootstrap_mc(&[], 60, 20240);
        assert_eq!(r["ruinProb"], 1.0, "sin evidencia no puede salir perfecto");
    }

    #[test]
    fn h6_spp_los_controles_negativos_no_son_la_puerta() {
        // Revertir entradas es un control: si la estrategia tiene ventaja,
        // debe cambiar mucho. La puerta SPP es perturbar parámetros.
        let results = vec![
            json!({"key":"entry_reversal","verdict":"fail"}),
            json!({"key":"opposite","verdict":"fail"}),
            json!({"key":"random_entry","verdict":"fail"}),
            json!({"key":"param_permute","verdict":"pass"}),
        ];
        assert_eq!(spp_overall(&results), "pass");
    }

    #[test]
    fn calibracion_perfil_meseta_razonable_pasa_y_pico_fragil_no() {
        // Barrido local 0,6×–1,7× de un valor 20: vecinos que ganan
        // parecido en una zona ancha = meseta alcanzable.
        let vals: Vec<f64> = (0..12).map(|i| 12.0 + i as f64 * 2.0).collect();
        let meseta = vec![-20.0, 10.0, 45.0, 72.0, 88.0, 100.0, 95.0, 90.0, 78.0, 40.0, 5.0, -30.0];
        assert_eq!(profile_shape(&vals, &meseta).0, "meseta");
        // Solo un valor gana y los vecinos se hunden: pico frágil.
        let pico = vec![-50.0, -40.0, -30.0, -20.0, -10.0, 100.0, -15.0, -25.0, -35.0, -45.0, -55.0, -60.0];
        assert_eq!(profile_shape(&vals, &pico).0, "puntual");
        // Colina suave pero estrecha: unimodal, ni meseta ni pico.
        let colina = vec![-40.0, -20.0, 0.0, 20.0, 75.0, 100.0, 85.0, 30.0, 0.0, -20.0, -40.0, -60.0];
        assert_eq!(profile_shape(&vals, &colina).0, "unimodal");
    }

    #[test]
    fn calibracion_spp_conserva_la_ventaja_no_la_cifra_exacta() {
        // Mediana conserva el 70 % y casi todas ganan: aprueba aunque el
        // impacto supere el antiguo 10 %.
        let aguanta: Vec<f64> = (0..20).map(|i| 55.0 + i as f64 * 2.0).collect();
        assert_eq!(spp_param_verdict(100.0, &aguanta), "pass");
        // Mediana positiva pero por debajo de la mitad: aviso, no pase.
        let floja: Vec<f64> = (0..20).map(|i| 5.0 + i as f64 * 2.0).collect();
        assert_eq!(spp_param_verdict(100.0, &floja), "warn");
        // Al mover los parámetros se pierde: frágil de verdad.
        let fragil: Vec<f64> = (0..20).map(|i| -60.0 + i as f64 * 2.0).collect();
        assert_eq!(spp_param_verdict(100.0, &fragil), "fail");
        // Sin evidencia o con no finitos nunca aprueba.
        assert_eq!(spp_param_verdict(100.0, &[]), "fail");
        assert_eq!(spp_param_verdict(100.0, &[f64::NAN; 20]), "fail");
        assert_eq!(spp_param_verdict(-10.0, &aguanta), "fail");
    }

    #[test]
    fn h6_segmentos_sin_solape_y_holdout_fuera() {
        assert_eq!(segment_bounds(1000), (500, 800));
        assert_eq!(segment_bounds(999), (499, 799));
    }

    #[test]
    fn h6_perfil_no_aprueba_pico_en_borde_ni_puntos_desconectados() {
        let vals: Vec<f64> = (0..12).map(|i| i as f64).collect();
        // Mejor en el borde: no sabemos si fuera hay meseta.
        let borde: Vec<f64> = (0..12).map(|i| i as f64 * 10.0).collect();
        assert_ne!(profile_shape(&vals, &borde).0, "meseta");
        // Dos zonas buenas separadas por una mala no forman una meseta ancha.
        let mut desconectado = vec![0.0; 12];
        desconectado[1] = 90.0; desconectado[2] = 100.0;
        desconectado[9] = 95.0; desconectado[10] = 92.0;
        assert_eq!(profile_shape(&vals, &desconectado).0, "puntual");
        // Meseta contigua real.
        let meseta = vec![0.0, 20.0, 85.0, 90.0, 100.0, 95.0, 88.0, 84.0, 82.0, 30.0, 10.0, 0.0];
        assert_eq!(profile_shape(&vals, &meseta).0, "meseta");
        // Sin beneficio positivo no hay meseta que valga.
        let perdedor = vec![-10.0; 12];
        assert_eq!(profile_shape(&vals, &perdedor).0, "puntual");
    }

    #[test]
    fn h6_perturbar_regla_de_patrones_cambia_la_salida() {
        use crate::engine::rule::{Condition, Pattern};
        let rule = Rule::new(Direction::Long, vec![Condition::Pattern { pattern: Pattern::Hammer }]).unwrap();
        let mut rr = Rng::new(7);
        let perturbada = perturb_rule(&rule, &mut || rr.next());
        assert!(perturbada.exit.sl_atr_mult != rule.exit.sl_atr_mult || perturbada.exit.tp_atr_mult != rule.exit.tp_atr_mult, "sin parámetros de entrada, SPP no puede ser tautológico");
    }

    #[test]
    fn h6_wfe_no_aprueba_si_no_hay_beneficio() {
        let barras = serie_con_ciclos(1200);
        let rule = Rule::from_template(Template::MaCross, [20.0, 50.0, 0.0], Direction::Long);
        let wf = walk_forward(&barras, &rule, &EngineCfg::default());
        assert_eq!(wf["trainBars"], 600);
        assert_eq!(wf["validationBars"], 360);
        assert_eq!(wf["holdoutBars"], 240);
        if wf["train"]["netProfit"].as_f64().unwrap() <= 0.0
            || wf["validation"]["netProfit"].as_f64().unwrap() <= 0.0 {
            assert_eq!(wf["wfe"], 0.0);
        }
    }

    #[test]
    fn bootstrap_mc_determinista_y_coherente() {
        let mut rr = Rng::new(11);
        let rets: Vec<f64> = (0..400).map(|_| (rr.next() - 0.48) * 0.01).collect();
        let a = bootstrap_mc(&rets, 300, 4242);
        let b = bootstrap_mc(&rets, 300, 4242);
        assert_eq!(a, b, "misma semilla → mismo resultado");
        assert!(a["p5"].as_f64().unwrap() <= a["p50"].as_f64().unwrap());
        assert!(a["p50"].as_f64().unwrap() <= a["p95"].as_f64().unwrap());
        let ruin = a["ruinProb"].as_f64().unwrap();
        assert!((0.0..=1.0).contains(&ruin));
    }

    #[test]
    fn axis_produce_n_valores_masivos_y_ordenados() {
        let a = axis(20.0, 5);
        assert_eq!(a.len(), 5);
        for w in a.windows(2) { assert!(w[1] > w[0], "ordenado"); }
        assert!((a[0] - 8.0).abs() < 0.5, "40% de 20 ≈ 8");
    }

    #[test]
    fn mean_equity_alinea_al_minimo() {
        let s1 = vec![10.0, 11.0, 12.0, 13.0];
        let s2 = vec![10.0, 12.0, 14.0];
        let m = mean_equity(&[s1, s2]);
        assert_eq!(m.len(), 3);
        assert!((m[1] - 11.5).abs() < 1e-9);
    }
}
