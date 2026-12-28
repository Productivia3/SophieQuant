//! engine/robust.rs — filtros por cualquier métrica y score de robustez.
//!
//! Dos cosas que el generador V1 no tenia:
//!
//! 1. **Filtros por cualquier métrica**: el usuario puede exigir que la estrategia
//!    cumpla cualquier métrica del motor (PF, Sharpe, Max DD, R², Z-score...) con
//!    el operador que quiera, en lugar de los dos filtros fijos.
//! 2. **Selección por robustez** (el "advanced robustness" del original): entre las
//!    estrategias que pasan los filtros, no gana la que mas beneficio da, sino la
//!    que aguanta mejor fuera de muestra y frente a perturbaciones.
//!
//! El score es explicable: cada componente tiene su peso y su significado, y se
//! muestra en la interfaz. Nada de "una caja negra que decide".

use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;

use super::backtest;
use super::metrics;
use super::rule::Rule;
use super::types::{Bar, EngineCfg, Metrics};
#[cfg(test)]
use super::rule::ExitManagement;
#[cfg(test)]
use super::rules::Template;
#[cfg(test)]
use super::types::Direction;

/// Un filtro del generador: métrica, operador y valor.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetricFilter {
    /// Clave de la métrica (ver `metric_value`).
    pub metric: String,
    /// ">=", "<=", ">" o "<".
    pub op: String,
    pub value: f64,
}

impl MetricFilter {
    pub fn new(metric: &str, op: &str, value: f64) -> Self {
        Self { metric: metric.into(), op: op.into(), value }
    }
}

/// Métricas por las que se puede filtrar, con su etiqueta para la interfaz.
pub const METRICAS: [(&str, &str, &str); 12] = [
    ("profitFactor", "Profit factor", "profit_factor"),
    ("sharpe", "Sharpe", "sharpe"),
    ("sortino", "Sortino", "sortino"),
    ("maxDD", "Drawdown máximo (%)", "max_dd"),
    ("rdd", "Recovery factor", "rdd"),
    ("netProfit", "Beneficio neto", "net_profit"),
    ("grossProfit", "Beneficio bruto", "gross_profit"),
    ("winRate", "Tasa de acierto", "win_rate"),
    ("zScore", "Z-score", "z_score"),
    ("rSquared", "R²", "r_squared"),
    ("avgTrade", "Beneficio medio por operación", "avg_trade"),
    ("nTrades", "Número de operaciones", "n_trades"),
];

/// Valor de una métrica por su clave. `None` si la clave no existe.
pub fn metric_value(m: &Metrics, key: &str) -> Option<f64> {
    Some(match key {
        "profitFactor" => m.profit_factor,
        "sharpe" => m.sharpe,
        "sortino" => m.sortino,
        "maxDD" => m.max_dd,
        "rdd" => m.rdd,
        "netProfit" => m.net_profit,
        "grossProfit" => m.gross_profit,
        "winRate" => m.win_rate,
        "zScore" => m.z_score,
        "rSquared" => m.r_squared,
        "avgTrade" => m.avg_trade,
        "nTrades" => m.n_trades as f64,
        _ => return None,
    })
}

/// ¿La métrica existe? (para validar la configuración antes de generar)
pub fn metric_exists(key: &str) -> bool {
    METRICAS.iter().any(|(k, _, _)| *k == key)
}

/// Compara un valor con el operador del filtro.
fn compare(value: f64, op: &str, limit: f64) -> bool {
    if !value.is_finite() || !limit.is_finite() { return false; }
    match op {
        ">=" => value >= limit,
        "<=" => value <= limit,
        ">" => value > limit,
        "<" => value < limit,
        // operador desconocido: no se cumple (fail closed)
        _ => false,
    }
}

/// ¿La estrategia cumple todos los filtros?
pub fn passes(m: &Metrics, filters: &[MetricFilter], min_trades: u32) -> bool {
    if !m.net_profit.is_finite() || !m.profit_factor.is_finite() || !m.max_dd.is_finite() {
        return false;
    }
    if m.n_trades < min_trades {
        return false;
    }
    for f in filters {
        match metric_value(m, &f.metric) {
            Some(v) => {
                if !compare(v, &f.op, f.value) {
                    return false;
                }
            }
            // métrica desconocida: no se cumple (fail closed)
            None => return false,
        }
    }
    true
}

/// ¿Cumple esta métrica este filtro? Sin asignar JSON: es la versión
/// barata para contar descartes dentro de la búsqueda (R3.9).
pub fn filter_ok(m: &Metrics, f: &MetricFilter) -> bool {
    metric_value(m, &f.metric)
        .map(|v| compare(v, &f.op, f.value))
        .unwrap_or(false)
}

/// Resultado del filtro para una estrategia concreta (para explicar en la UI).
#[cfg(test)]
pub fn filter_report(m: &Metrics, filters: &[MetricFilter]) -> Vec<Value> {
    filters
        .iter()
        .map(|f| {
            let v = metric_value(m, &f.metric);
            let ok = v.map(|val| compare(val, &f.op, f.value)).unwrap_or(false);
            json!({
                "metric": f.metric,
                "op": f.op,
                "limit": f.value,
                "value": v,
                "ok": ok,
            })
        })
        .collect()
}

// ── score de robustez ────────────────────────────────────────────────

/// Componentes del score de robustez. Todos van de 0 a 100.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Robustness {
    /// Eficiencia walk-forward (cuánto se conserva fuera de muestra).
    pub wfe: f64,
    /// Supervivencia frente al remuestreo de operaciones (1 - prob. de ruinazo).
    pub mc_survival: f64,
    /// Estabilidad de las permutaciones (SPP): 100 sin fallos, 50 con avisos, 0 con fallos.
    pub spp: f64,
    /// Forma del perfil de optimización: 100 meseta, 60 unimodal, 20 puntual.
    pub perfil: f64,
    /// Score final 0-100.
    pub score: f64,
    /// true si el score incluye SPP y perfil (etapa "avanzada").
    pub avanzado: bool,
    /// true solo cuando todas las comprobaciones estrictas pasan.
    #[serde(default)]
    pub calificado: bool,
    /// Comprobaciones estrictas que no superó la candidata.
    #[serde(default)]
    pub fallos: Vec<String>,
}

impl Default for Robustness {
    fn default() -> Self {
        Self {
            wfe: 0.0, mc_survival: 0.0, spp: 0.0, perfil: 0.0,
            score: 0.0, avanzado: false, calificado: false, fallos: vec![],
        }
    }
}

fn clamp01(v: f64) -> f64 {
    if v.is_finite() { v.max(0.0).min(1.0) } else { 0.0 }
}

/// Score rápido: walk-forward + Monte Carlo. Coste: 2 backtests + un remuestreo.
#[cfg(test)]
pub fn quick(bars: &[Bar], tmpl: Template, params: [f64; 3], cfg: &EngineCfg, dir: Direction) -> Robustness {
    let mut rule = Rule::from_template(tmpl, params, dir);
    rule.exit = ExitManagement {
        sl_atr_mult: cfg.sl_atr_mult, tp_atr_mult: cfg.tp_atr_mult,
        trailing_atr_mult: cfg.trailing_atr_mult,
    };
    quick_rule(bars, &rule, cfg)
}

pub fn quick_rule(bars: &[Bar], rule: &Rule, cfg: &EngineCfg) -> Robustness {
    let wfe = super::ops::wfe_of_rule(bars, rule, cfg);
    // Monte Carlo solo sobre entrenamiento y con muestra mínima: sin
    // operaciones no hay supervivencia que valga.
    let train = super::ops::train_bars(bars);
    let out = backtest::run_rule(train, rule, cfg).unwrap_or_default();
    let mc_survival = if out.trades.len() < 20 {
        0.0
    } else {
        let rets = metrics::equity_series(&out.trades, cfg.initial_balance, usize::MAX);
        let rets = super::ops::returns_of(&rets);
        let mc = super::ops::bootstrap_mc(&rets, 60, 20240);
        let ruin = mc["ruinProb"].as_f64().unwrap_or(1.0);
        clamp01(1.0 - ruin) * 100.0
    };
    let wfe_score = wfe.max(0.0).min(100.0);
    let score = 0.5 * wfe_score + 0.5 * mc_survival;
    Robustness {
        wfe: round2(wfe),
        mc_survival: round2(mc_survival),
        spp: 0.0,
        perfil: 0.0,
        score: round2(score),
        avanzado: false,
        calificado: false,
        fallos: vec![],
    }
}

pub fn full_rule(bars: &[Bar], rule: &Rule, cfg: &EngineCfg) -> Robustness {
    let mut r = quick_rule(bars, rule, cfg);
    let core = super::ops::StrategyCore::from_rule(
        0, "candidata".into(), rule.clone(), bars.to_vec());
    let spp_result = super::ops::spp(&core, cfg);
    r.spp = spp_result.as_ref()
        .ok()
        .and_then(|v| spp_parameter_result(v))
        .map(|result| verdict_score(result["verdict"].as_str().unwrap_or("fail")))
        .unwrap_or(0.0);
    let train_cut = super::ops::segment_bounds(bars.len()).0;
    let profile_core = super::ops::StrategyCore::from_rule(
        core.id, core.name.clone(), rule.clone(), bars[..train_cut].to_vec());
    let profile_result = super::ops::opt_profile_all(&profile_core, cfg);
    r.perfil = match &profile_result {
        Ok(v) => v["profiles"].as_array().map(|profiles| {
            profiles.iter().map(|p| profile_score(p["shape"].as_str().unwrap_or("puntual")))
                .fold(100.0_f64, f64::min)
        }).unwrap_or(0.0),
        Err(_) => 0.0,
    };

    let tests: Vec<String> = super::verdicts::MC_TESTS.iter().map(|test| test.to_string()).collect();
    let mc_result = super::ops::mc_suite(&core, cfg, &tests, 60);
    let mc_pass = mc_result.as_ref().map(|v| failed_mc_tests(v).is_empty()).unwrap_or(false);
    let spp_pass = spp_result.as_ref().map(spp_passes_strict).unwrap_or(false);
    let profile_pass = profile_result.as_ref().map(|v| {
        v["profiles"].as_array().map(|profiles| {
            // Sin picos puntuales y mayoría en meseta: exigir meseta en
            // todos los parámetros haría la puerta casi inalcanzable.
            let mesetas = profiles.iter().filter(|p| p["shape"] == "meseta").count();
            !profiles.is_empty()
                && profiles.iter().all(|p| p["shape"] != "puntual")
                && mesetas * 2 >= profiles.len()
        }).unwrap_or(false)
    }).unwrap_or(false);
    let (train_end, validation_end) = super::ops::segment_bounds(bars.len());
    let oos = super::ops::segment_metrics(bars, rule, cfg, train_end, validation_end);
    r.fallos = qualification_failures(r.wfe, &oos, mc_pass, spp_pass, profile_pass);
    if !mc_pass {
        r.fallos.retain(|failure| failure != "al menos una prueba Monte Carlo fallida");
        r.fallos.extend(mc_result.as_ref().map(|v| failed_mc_tests(v)).unwrap_or_else(|e| {
            vec![format!("Monte Carlo no evaluable: {e}")]
        }));
    }
    if !spp_pass {
        r.fallos.retain(|failure| failure != "al menos una prueba SPP no aprobada");
        r.fallos.push(spp_result.as_ref().ok()
            .and_then(|v| spp_parameter_result(v))
            .map(|result| format!(
                "SPP: perturbación de parámetros {} (impacto {} %)",
                result["verdict"].as_str().unwrap_or("sin veredicto"),
                result["impactPct"].as_f64().unwrap_or(0.0),
            ))
            .unwrap_or_else(|| spp_result.as_ref().err()
                .map(|e| format!("SPP no evaluable: {e}"))
                .unwrap_or_else(|| "SPP: falta el resultado de perturbación de parámetros".into())));
    }
    if !profile_pass {
        r.fallos.retain(|failure| failure != "perfil con pico puntual o sin mayoría en meseta");
        r.fallos.extend(profile_result.as_ref().map(|v| failed_profiles(v)).unwrap_or_else(|e| {
            vec![format!("Perfil no evaluable: {e}")]
        }));
    }
    r.calificado = r.fallos.is_empty();

    r.score = round2(0.35 * r.wfe.max(0.0).min(100.0)
        + 0.30 * r.mc_survival
        + 0.20 * r.spp
        + 0.15 * r.perfil);
    r.avanzado = true;
    r
}

fn profile_score(shape: &str) -> f64 {
    match shape {
        "meseta" => 100.0,
        "unimodal" => 60.0,
        _ => 20.0,
    }
}

fn verdict_score(verdict: &str) -> f64 {
    match verdict {
        "pass" => 100.0,
        "warn" => 50.0,
        _ => 0.0,
    }
}

fn spp_parameter_result(result: &Value) -> Option<&Value> {
    let results = result["results"].as_array()?;
    let mut parameter_results = results.iter().filter(|item| item["key"] == "param_permute");
    let parameter_result = parameter_results.next()?;
    if parameter_results.next().is_some() {
        return None;
    }
    Some(parameter_result)
}

// Reversals and random entries are negative controls, not variants expected to
// preserve the strategy's edge; strict SPP qualifies the parameter perturbation.
fn spp_passes_strict(result: &Value) -> bool {
    spp_parameter_result(result)
        .map(|parameter_result| parameter_result["verdict"] == "pass")
        .unwrap_or(false)
}

fn failed_mc_tests(result: &Value) -> Vec<String> {
    let results = match result["results"].as_array() {
        Some(results) => results,
        None => return vec!["Monte Carlo: suite sin resultados".into()],
    };
    let mut failures = Vec::new();
    for test in super::verdicts::MC_TESTS {
        match results.iter().find(|item| item["test"] == test) {
            Some(item) if item["passed"] == true => {}
            Some(_) => failures.push(format!("Monte Carlo: {test}")),
            None => failures.push(format!("Monte Carlo: {test} sin resultado")),
        }
    }
    if results.len() != super::verdicts::MC_TESTS.len() {
        failures.push("Monte Carlo: suite incompleta".into());
    }
    failures
}

fn failed_profiles(result: &Value) -> Vec<String> {
    let profiles = match result["profiles"].as_array() {
        Some(profiles) if !profiles.is_empty() => profiles,
        _ => return vec!["Perfil: sin perfiles evaluables".into()],
    };
    profiles.iter()
        .filter(|profile| profile["shape"] != "meseta")
        .map(|profile| format!(
            "Perfil fuera de meseta: {} ({})",
            profile["param"].as_str().unwrap_or("parámetro sin nombre"),
            profile["shape"].as_str().unwrap_or("sin forma"),
        ))
        .collect()
}

#[cfg(test)]
fn strictly_qualified(wfe: f64, oos: &Metrics, mc_pass: bool, spp_pass: bool, profile_pass: bool) -> bool {
    qualification_failures(wfe, oos, mc_pass, spp_pass, profile_pass).is_empty()
}

/// Puertas de calificación: todas deben cumplirse. Sin evidencia suficiente
/// no hay PASS, y un NaN nunca aprueba.
fn qualification_failures(
    wfe: f64,
    oos: &Metrics,
    mc_pass: bool,
    spp_pass: bool,
    profile_pass: bool,
) -> Vec<String> {
    let mut failures = Vec::new();
    if !wfe.is_finite() || wfe < super::verdicts::WFE_PASS {
        failures.push(format!("WFE inferior al {} %", super::verdicts::WFE_PASS));
    }
    if oos.n_trades < super::verdicts::MIN_OOS_TRADES {
        failures.push(format!(
            "sin evidencia suficiente: {} de {} operaciones en validación OOS",
            oos.n_trades, super::verdicts::MIN_OOS_TRADES
        ));
    }
    if !oos.net_profit.is_finite() || !oos.profit_factor.is_finite()
        || oos.net_profit <= 0.0 || oos.profit_factor <= 1.0 {
        failures.push(format!(
            "validación OOS no rentable (beneficio {:.2}, PF {:.2})",
            oos.net_profit, oos.profit_factor
        ));
    }
    if !oos.max_dd.is_finite() || oos.max_dd > super::verdicts::MAX_DD_PASS {
        failures.push(format!(
            "drawdown en validación OOS del {:.1} % (máximo {} %)",
            oos.max_dd, super::verdicts::MAX_DD_PASS
        ));
    }
    if !mc_pass {
        failures.push("al menos una prueba Monte Carlo fallida".into());
    }
    if !spp_pass {
        failures.push("al menos una prueba SPP no aprobada".into());
    }
    if !profile_pass {
        failures.push("perfil con pico puntual o sin mayoría en meseta".into());
    }
    failures
}

/// Pesos del score avanzado (se muestran en la interfaz).
pub const PESOS_AVANZADO: [(&str, f64, &str); 4] = [
    ("wfe", 0.35, "Eficiencia walk-forward: cuánto se conserva fuera de muestra"),
    ("mc", 0.30, "Supervivencia frente al remuestreo de operaciones"),
    ("spp", 0.20, "Estabilidad frente a las permutaciones de la regla (SPP)"),
    ("perfil", 0.15, "Forma del perfil: meseta (plano) frente a pico aislado"),
];

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(pf: f64, sharpe: f64, dd: f64, trades: u32) -> Metrics {
        Metrics { profit_factor: pf, sharpe, max_dd: dd, n_trades: trades, ..Default::default() }
    }

    #[test]
    fn el_filtro_acepta_cualquier_metrica() {
        let mm = m(1.4, 1.2, 12.0, 100);
        assert!(passes(&mm, &[MetricFilter::new("profitFactor", ">=", 1.3)], 20));
        assert!(!passes(&mm, &[MetricFilter::new("profitFactor", ">=", 1.5)], 20));
        assert!(passes(&mm, &[MetricFilter::new("sharpe", ">=", 1.0)], 20));
        assert!(passes(&mm, &[MetricFilter::new("maxDD", "<=", 15.0)], 20));
        assert!(passes(&mm, &[MetricFilter::new("nTrades", ">=", 50.0)], 20));
    }

    #[test]
    fn todos_los_filtros_deben_cumplirse() {
        let mm = m(1.4, 1.2, 12.0, 100);
        let fs = vec![
            MetricFilter::new("profitFactor", ">=", 1.3),
            MetricFilter::new("maxDD", "<=", 15.0),
        ];
        assert!(passes(&mm, &fs, 20));
        let fs2 = vec![
            MetricFilter::new("profitFactor", ">=", 1.3),
            MetricFilter::new("maxDD", "<=", 5.0),
        ];
        assert!(!passes(&mm, &fs2, 20));
    }

    #[test]
    fn un_operador_o_metrica_desconocida_no_pasa() {
        let mm = m(1.4, 1.2, 12.0, 100);
        assert!(!passes(&mm, &[MetricFilter::new("noExiste", ">=", 0.0)], 20));
        assert!(!passes(&mm, &[MetricFilter::new("sharpe", "~", 1.0)], 20));
        // y por debajo del mínimo de operaciones tampoco pasa
        assert!(!passes(&mm, &[], 200));
    }

    #[test]
    fn el_informe_de_filtros_explica_cada_uno() {
        let mm = m(1.4, 1.2, 12.0, 100);
        let rep = filter_report(&mm, &[MetricFilter::new("profitFactor", ">=", 1.3)]);
        assert_eq!(rep.len(), 1);
        assert_eq!(rep[0]["ok"], true);
        assert_eq!(rep[0]["value"], 1.4);
    }

    #[test]
    fn todas_las_metricas_publicadas_existen() {
        for (key, _, _) in METRICAS {
            assert!(metric_exists(key), "falta {key}");
            assert!(metric_value(&m(1.0, 1.0, 1.0, 10), key).is_some(), "sin valor {key}");
        }
    }

    #[test]
    fn calificacion_estricta_exige_todas_las_validaciones_y_muestra_oos() {
        let oos = Metrics { n_trades: 30, net_profit: 100.0, profit_factor: 1.4, max_dd: 10.0, ..Default::default() };
        assert!(strictly_qualified(50.0, &oos, true, true, true));
        assert!(!strictly_qualified(49.99, &oos, true, true, true));
        assert!(!strictly_qualified(f64::NAN, &oos, true, true, true));
        let pocas = Metrics { n_trades: 29, ..oos.clone() };
        assert!(!strictly_qualified(50.0, &pocas, true, true, true));
        let perdedora = Metrics { net_profit: -5.0, profit_factor: 0.9, ..oos.clone() };
        assert!(!strictly_qualified(50.0, &perdedora, true, true, true));
        let dd = Metrics { max_dd: 45.0, ..oos.clone() };
        assert!(!strictly_qualified(50.0, &dd, true, true, true));
        assert!(!strictly_qualified(50.0, &oos, false, true, true));
        assert!(!strictly_qualified(50.0, &oos, true, false, true));
        assert!(!strictly_qualified(50.0, &oos, true, true, false));
    }

    #[test]
    fn explica_cada_criterio_de_robustez_estricta_fallido() {
        let oos = Metrics { n_trades: 4, net_profit: -10.0, profit_factor: 0.8, max_dd: 40.0, ..Default::default() };
        let failures = qualification_failures(20.0, &oos, false, false, false);
        assert_eq!(failures.len(), 7);
        assert!(failures.iter().any(|failure| failure.contains("WFE")));
        assert!(failures.iter().any(|failure| failure.contains("operaciones en validación OOS")));
        assert!(failures.iter().any(|failure| failure.contains("Monte Carlo")));
        assert!(failures.iter().any(|failure| failure.contains("SPP")));
        assert!(failures.iter().any(|failure| failure.contains("meseta")));
    }

    #[test]
    fn spp_estricto_exige_perturbacion_de_parametros_no_controles_negativos() {
        let result = json!({
            "results": [
                {"key": "entry_reversal", "verdict": "fail"},
                {"key": "opposite", "verdict": "fail"},
                {"key": "random_entry", "verdict": "fail"},
                {"key": "param_permute", "verdict": "pass"}
            ]
        });
        assert!(spp_passes_strict(&result));
        assert_eq!(verdict_score(spp_parameter_result(&result).unwrap()["verdict"].as_str().unwrap()), 100.0);
    }

    #[test]
    fn spp_estricto_falla_si_no_hay_perturbacion_aprobada_o_es_ambigua() {
        assert!(!spp_passes_strict(&json!({"results": [
            {"key": "entry_reversal", "verdict": "pass"}
        ]})));
        assert!(!spp_passes_strict(&json!({"results": [
            {"key": "param_permute", "verdict": "warn"}
        ]})));
        assert!(!spp_passes_strict(&json!({"results": [
            {"key": "param_permute", "verdict": "pass"},
            {"key": "param_permute", "verdict": "pass"}
        ]})));
    }

    #[test]
    fn diagnostico_estricto_identifica_tests_monte_carlo_y_parametros() {
        let mc = json!({"results": [
            {"test": "shuffle", "passed": true},
            {"test": "skip", "passed": false},
            {"test": "randomize_params", "passed": true},
            {"test": "drawdown", "passed": true},
            {"test": "duplicate", "passed": false},
            {"test": "skip_certain", "passed": true}
        ]});
        assert_eq!(
            failed_mc_tests(&mc),
            vec!["Monte Carlo: skip", "Monte Carlo: duplicate"]
        );
        let profile = json!({"profiles": [
            {"param": "p1 · Fast", "shape": "meseta"},
            {"param": "p2 · Slow", "shape": "unimodal"}
        ]});
        assert_eq!(
            failed_profiles(&profile),
            vec!["Perfil fuera de meseta: p2 · Slow (unimodal)"]
        );
    }
}
