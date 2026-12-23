//! engine/genetic.rs — generador V1: búsqueda aleatoria + evolución simple
//! (mutación gaussiana sobre los supervivientes) paralelizada con rayon.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::backtest;
use super::robust::{self, MetricFilter, Robustness};
use super::rules::Template;
use super::types::{BacktestOutput, Bar, Direction, EngineCfg};

pub trait BuildReporter: Send + Sync {
    /// llamado desde hilos del build; cancel = true para abortar
    fn report(&self, level: &str, msg: &str, passed: u32, total: u32, progress: f64);
    fn cancelled(&self) -> bool;
    /// pausa: el bucle espera sin gastar CPU hasta que se reanude
    fn paused(&self) -> bool { false }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BuildConfig {
    pub kind: String,
    pub symbol_id: i64,
    pub timeframe: String,
    pub template_id: i64,   // 1|2|3
    pub n_target: u32,
    /// Filtros por cualquier metrica (antes: PF minimo y DD maximo fijos).
    pub filters: Vec<MetricFilter>,
    /// Numero minimo de operaciones para considerar valida una estrategia.
    pub min_trades: u32,
    /// Exigir validaciones estrictas y ordenar por score de robustez.
    pub por_robustez: bool,
    pub monte_carlo: bool,
    pub n_iterations: u32,  // presupuesto de backtests
}

impl Default for BuildConfig {
    fn default() -> Self {
        Self {
            kind: "builder".into(),
            symbol_id: 1, timeframe: "m1".into(), template_id: 1,
            n_target: 100,
            filters: vec![
                MetricFilter::new("profitFactor", ">=", 1.15),
                MetricFilter::new("maxDD", "<=", 35.0),
            ],
            min_trades: 20,
            por_robustez: true,
            monte_carlo: true, n_iterations: 4000,
        }
    }
}

#[derive(Clone)]
pub struct GenStrat {
    pub tmpl: Template,
    pub params: [f64; 3],
    /// Compra o venta: dimensión del genoma, no una condición de entrada
    /// (no consume del máximo de 3 de D5).
    pub direction: Direction,
    pub name: String,
    pub result: BacktestOutput,
    /// Componentes del score de robustez (0-100) y su score final.
    pub robust: Robustness,
}

pub struct BuildOutcome {
    pub strategies: Vec<GenStrat>,
    pub summary: String,
}

fn base_filter_rank(candidate: &GenStrat, bcfg: &BuildConfig) -> (usize, f64, f64) {
    let metrics = &candidate.result.metrics;
    let min_trades = if bcfg.min_trades == 0 {
        1.0
    } else {
        (metrics.n_trades as f64 / bcfg.min_trades as f64).min(1.0)
    };
    let mut passed = usize::from(metrics.n_trades >= bcfg.min_trades);
    let mut proximity = min_trades;

    for filter in &bcfg.filters {
        let value = robust::metric_value(metrics, &filter.metric).unwrap_or(f64::NEG_INFINITY);
        let ok = match filter.op.as_str() {
            ">=" => value >= filter.value,
            "<=" => value <= filter.value,
            ">" => value > filter.value,
            "<" => value < filter.value,
            _ => false,
        };
        if ok {
            passed += 1;
            proximity += 1.0;
        } else if value.is_finite() {
            let scale = value.abs().max(filter.value.abs()).max(1.0);
            let shortfall = match filter.op.as_str() {
                ">=" | ">" => (filter.value - value).max(0.0),
                "<=" | "<" => (value - filter.value).max(0.0),
                _ => scale,
            };
            proximity += (1.0 - shortfall / scale).clamp(0.0, 0.999);
        }
    }

    (passed, proximity, metrics.profit_factor)
}

/// La población inicial explora compra y venta por igual (mitad y mitad).
fn direction_seed(i: usize) -> Direction {
    if i % 2 == 0 { Direction::Long } else { Direction::Short }
}

fn next_generation(
    generation: usize,
    template_id: i64,
    passed: &[GenStrat],
    elites: &[GenStrat],
) -> Vec<(Template, Direction, [f64; 3])> {
    let templates = [Template::MaCross, Template::RsiReversion, Template::AtrBreakout];
    (0..24)
        .map(|i| {
            let base = if !passed.is_empty() && i % 2 == 1 {
                let candidate = &passed[i % passed.len()];
                (candidate.tmpl, candidate.direction, candidate.params)
            } else if passed.is_empty() && !elites.is_empty() && i % 2 == 1 {
                let candidate = &elites[(generation + i) % elites.len()];
                (candidate.tmpl, candidate.direction, candidate.params)
            } else if template_id > 0 {
                let template = Template::from_id(template_id).unwrap_or(templates[i % 3]);
                (template, direction_seed(i), template.default_params())
            } else {
                (templates[i % 3], direction_seed(i), templates[i % 3].default_params())
            };
            // mutación de dirección: 1 de cada 8 hijos cambia de sentido;
            // el resto hereda el de su padre (o el de la semilla)
            let seed = generation as u64 * 97 + i as u64;
            let direction = if seed % 8 == 3 { base.1.opposite() } else { base.1 };
            (base.0, direction, mutate(base.2, 0.18, seed))
        })
        .collect()
}

/// Genera `n_target` estrategias que pasan los filtros, con un presupuesto máximo de iteraciones.
pub fn build(
    bars: &[Bar],
    cfg: &EngineCfg,
    bcfg: &BuildConfig,
    reporter: &dyn BuildReporter,
) -> BuildOutcome {
    let mut passed: Vec<GenStrat> = Vec::new();
    let n_target = bcfg.n_target.min(2000);
    let mut iterations_left: i64 = bcfg.n_iterations.max(200) as i64;
    let search_bars = if bcfg.por_robustez {
        let cut = (bars.len() * 6 / 10).max(60);
        if cut < 300 {
            return BuildOutcome {
                strategies: passed,
                summary: "No se pudo ejecutar: la robustez estricta requiere al menos 300 barras de entrenamiento; importa un dataset más largo.".into(),
            };
        }
        &bars[..cut]
    } else {
        bars
    };

    // población inicial: variantes de la plantilla elegida con params aleatorios
    let templates = [Template::MaCross, Template::RsiReversion, Template::AtrBreakout];
    let seeds: Vec<(Template, Direction, [f64; 3])> = (0..24)
        .map(|i| {
            let t = if bcfg.template_id > 0 {
                Template::from_id(bcfg.template_id).unwrap_or(templates[i % 3])
            } else {
                templates[i % 3]
            };
            (t, direction_seed(i), mutate(t.default_params(), 0.35, i as u64))
        })
        .collect();

    let mut current_gen: Vec<(Template, Direction, [f64; 3])> = seeds;

    // contador de rechazos por filtro: al final se dice cual esta bloqueando
    let rechazos: Vec<std::sync::atomic::AtomicU32> =
        (0..bcfg.filters.len().max(1)).map(|_| std::sync::atomic::AtomicU32::new(0)).collect();
    let rechazos_min_trades = std::sync::atomic::AtomicU32::new(0);
    let mut candidatos_evaluados = 0u32;
    let mut pasaron_filtros = 0u32;
    let mut elites: Vec<GenStrat> = Vec::new();
    let mut mejor_profit_factor = 0.0f64;
    let mut mejor_recovery_factor = f64::NEG_INFINITY;
    let mut max_operaciones = 0u32;

    for gen in 0.. {
        if passed.len() >= n_target as usize || iterations_left <= 0 || reporter.cancelled() { break }
        // pausa: esperar sin gastar CPU hasta reanudar o cancelar
        while reporter.paused() && !reporter.cancelled() {
            std::thread::sleep(std::time::Duration::from_millis(150));
        }

        let evaluated: Vec<GenStrat> = current_gen
            .par_iter()
            .map(|(t, dir, p)| {
                let r = backtest::run_dir(search_bars, *t, *p, cfg, *dir);
                let filter_results = robust::filter_report(&r.metrics, &bcfg.filters);
                for (idx, result) in filter_results.iter().enumerate() {
                    if result["ok"] == false {
                        rechazos[idx].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
                let enough_trades = r.metrics.n_trades >= bcfg.min_trades;
                if !enough_trades {
                    rechazos_min_trades.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                GenStrat {
                    tmpl: *t,
                    params: *p,
                    direction: *dir,
                    name: format!("{} {} · {}", t.label(), gen_label(*t, p), dir.label_es()),
                    result: r,
                    robust: Robustness::default(),
                }
            })
            .collect();

        candidatos_evaluados += current_gen.len() as u32;
        for candidate in &evaluated {
            mejor_profit_factor = mejor_profit_factor.max(candidate.result.metrics.profit_factor);
            mejor_recovery_factor = mejor_recovery_factor.max(candidate.result.metrics.rdd);
            max_operaciones = max_operaciones.max(candidate.result.metrics.n_trades);
        }
        let batch: Vec<GenStrat> = evaluated.iter()
            .filter(|candidate| {
                robust::passes(&candidate.result.metrics, &bcfg.filters, bcfg.min_trades)
            })
            .cloned()
            .collect();
        pasaron_filtros += batch.len() as u32;
        elites.extend(evaluated);
        elites.sort_by(|a, b| {
            let (a_passed, a_proximity, a_pf) = base_filter_rank(a, bcfg);
            let (b_passed, b_proximity, b_pf) = base_filter_rank(b, bcfg);
            b_passed.cmp(&a_passed)
                .then_with(|| b_proximity.partial_cmp(&a_proximity).unwrap_or(std::cmp::Ordering::Equal))
                .then_with(|| b_pf.partial_cmp(&a_pf).unwrap_or(std::cmp::Ordering::Equal))
        });
        elites.dedup_by(|a, b| a.tmpl == b.tmpl && a.direction == b.direction && a.params == b.params);
        elites.truncate(24);
        iterations_left -= current_gen.len() as i64;
        passed.extend(batch.into_iter()
            .take(n_target as usize - passed.len().min(n_target as usize)));

        let p = if bcfg.n_iterations > 0 {
            (bcfg.n_iterations - iterations_left.max(0) as u32) as f64 / bcfg.n_iterations as f64
        } else { 1.0 };
        let progress = p;
        reporter.report(
            "info",
            &format!("generación {}: {} pasadas de {}", gen, passed.len(), bcfg.n_target),
            passed.len() as u32,
            bcfg.n_target,
            progress,
        );

        // nueva generación: mutación de TODOS los seeds (ya que no mutamos sobre los pasados
        // hasta tener variedad); intercalamos mutaciones de los survivors para converger
        current_gen = next_generation(gen as usize, bcfg.template_id, &passed, &elites);
    }

    // ── seleccion ──────────────────────────────────────────────────────
    // Con el modo estricto solo se conservan candidatos que pasan todas las
    // validaciones; el score ordena los que ya han quedado calificados.
    let mut robust_evaluated = 0usize;
    let mut robust_qualified = 0usize;
    let mut robust_summary = None;
    if bcfg.por_robustez && !passed.is_empty() {
        let evaluated = passed.len();
        robust_evaluated = evaluated;
        reporter.report(
            "info",
            &format!("evaluando robustez estricta de {evaluated} candidatos..."),
            0,
            bcfg.n_target,
            0.95,
        );
        passed = passed
            .into_par_iter()
            .map(|mut s| {
                s.robust = robust::full(bars, s.tmpl, s.params, cfg, s.direction);
                if !bcfg.monte_carlo {
                    s.robust.fallos.push("Monte Carlo integrado desactivado".into());
                    s.robust.calificado = false;
                }
                if s.robust.calificado {
                    s.result = backtest::run_dir(bars, s.tmpl, s.params, cfg, s.direction);
                }
                s
            })
            .collect();
        let qualified = passed.iter().filter(|s| s.robust.calificado).count();
        let mut robust_failures = std::collections::BTreeMap::<String, u32>::new();
        for candidate in &passed {
            for failure in &candidate.robust.fallos {
                *robust_failures.entry(failure.clone()).or_default() += 1;
            }
        }
        let detail = robust_failures.iter()
            .map(|(reason, count)| format!("{reason}: {count}"))
            .collect::<Vec<_>>()
            .join("; ");
        passed.retain(|s| s.robust.calificado);
        if qualified < evaluated {
            reporter.report(
                "warn",
                &format!("robustez estricta: {qualified}/{evaluated} candidatos calificados; fallos por criterio (pueden solaparse): {detail}"),
                qualified as u32, bcfg.n_target, 1.0,
            );
        }
        robust_qualified = qualified;
        robust_summary = Some(format!(
            "Robustez estricta: {qualified} de {evaluated} candidatos superaron todas las pruebas.{}",
            if detail.is_empty() { String::new() } else { format!(" Fallos por criterio (pueden solaparse): {detail}.") }
        ));
        passed.sort_by(|a, b| {
            b.robust.score.partial_cmp(&a.robust.score).unwrap_or(std::cmp::Ordering::Equal)
        });
    } else {
        // orden: mejor PF primero
        passed.sort_by(|a, b| b.result.metrics.profit_factor
            .partial_cmp(&a.result.metrics.profit_factor).unwrap_or(std::cmp::Ordering::Equal));
    }
    let mut summary = vec![format!(
        "Evaluación base: {candidatos_evaluados} candidatos; {pasaron_filtros} superaron todos los filtros y el mínimo de operaciones."
    )];
    if candidatos_evaluados > 0 {
        summary.push(format!(
            "Mejores métricas observadas en entrenamiento: Profit factor {}, Recovery factor {}, máximo {} operaciones.",
            (mejor_profit_factor * 100.0).round() / 100.0,
            ((if mejor_recovery_factor.is_finite() { mejor_recovery_factor } else { 0.0 }) * 100.0).round() / 100.0,
            max_operaciones
        ));
    }
    if rechazos_min_trades.load(std::sync::atomic::Ordering::Relaxed) > 0
        || rechazos.iter().any(|count| count.load(std::sync::atomic::Ordering::Relaxed) > 0)
    {
        summary.push("Los descartes por criterio pueden solaparse; un candidato puede incumplir varios.".into());
    }
    let min_trades_rejected = rechazos_min_trades.load(std::sync::atomic::Ordering::Relaxed);
    if min_trades_rejected > 0 {
        summary.push(format!(
            "Mínimo de operaciones (< {}): {min_trades_rejected} candidatos descartados.",
            bcfg.min_trades
        ));
    }
    for (idx, filter) in bcfg.filters.iter().enumerate() {
        let rejected = rechazos[idx].load(std::sync::atomic::Ordering::Relaxed);
        if rejected > 0 {
            let label = robust::METRICAS.iter()
                .find(|(key, _, _)| *key == filter.metric)
                .map(|(_, label, _)| *label)
                .unwrap_or(&filter.metric);
            summary.push(format!(
                "Filtro {label} {} {}: {rejected} candidatos descartados.",
                filter.op, filter.value
            ));
        }
    }
    if bcfg.por_robustez {
        let message = if pasaron_filtros == 0 {
            "Robustez estricta: no se evaluaron finalistas porque ningún candidato superó los filtros base.".to_string()
        } else {
            robust_summary.unwrap_or_else(|| format!(
                "Robustez estricta: {robust_qualified} de {robust_evaluated} candidatos superaron todas las pruebas."
            ))
        };
        summary.push(message);
    }
    let result_count = passed.len() as u32;
    if reporter.cancelled() {
        summary.push(format!("Generación cancelada; quedaron {result_count} estrategias calificadas."));
    } else if result_count >= n_target {
        summary.push(format!("Objetivo alcanzado: {result_count}/{n_target} estrategias."));
    } else {
        summary.push(format!(
            "No se alcanzó el objetivo de {n_target} estrategias: solo {result_count} superaron todos los criterios con el presupuesto de búsqueda configurado."
        ));
    }

    BuildOutcome { strategies: passed, summary: summary.join("\n") }
}

fn gen_label(t: Template, p: &[f64; 3]) -> String {
    match t {
        Template::MaCross => format!("{}·{}", p[0], p[1]),
        Template::RsiReversion => format!("{}·{}", p[0], p[1]),
        Template::AtrBreakout => format!("{}·{}", p[0], p[1]),
    }
}

/// mutación gaussiana determinística por seed (mismo seed → mismos params)
fn mutate(base: [f64; 3], strength: f64, seed: u64) -> [f64; 3] {
    let mut s = xorshift(seed);
    base.map(|v| {
        if v == 0.0 { return 0.0 }
        let noise = (rnd(&mut s) - 0.5) * 2.0 * strength * v.abs() + (rnd(&mut s) - 0.5) * strength;
        let n = v + noise;
        n.max(2.0).min(400.0)
    })
}

fn xorshift(mut x: u64) -> u64 {
    x ^= x << 13; x ^= x >> 7; x ^= x << 17; x
}
fn rnd(state: &mut u64) -> f64 {
    *state = xorshift(*state);
    (*state % 10_000) as f64 / 10_000.0
}

// ── tests del generador ───────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;
    use super::super::types::Metrics;

    /// Serie sintética con cruces (igual que la de backtest; aquí duplicada
    /// porque los mod test no se ven entre sí).
    fn serie(n: usize) -> Vec<Bar> {
        let t0 = 1_700_000_000i64;
        (0..n).map(|i| {
            let w = i as f64 / 24.0;
            let base = 1.1000 + i as f64 * 0.00002;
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

    /// Reporter mudo para los tests.
    struct SilentReporter;

    impl BuildReporter for SilentReporter {
        fn report(&self, _l: &str, _m: &str, _p: u32, _t: u32, _g: f64) {}
        fn cancelled(&self) -> bool { false }
    }

    #[test]
    fn build_es_deterministico_mismo_config_mismo_resultado() {
        let bars = serie(800);
        let cfg = EngineCfg::default();
        let mut bcfg = BuildConfig::default();
        bcfg.n_target = 4;
        bcfg.n_iterations = 500;
        bcfg.template_id = 1;   // MaCross

        let r1 = build(&bars, &cfg, &bcfg, &SilentReporter);
        let r2 = build(&bars, &cfg, &bcfg, &SilentReporter);

        // mismo equilibrio de supervivientes y mismos params en el mismo orden
        assert_eq!(r1.strategies.len(), r2.strategies.len(), "mismo nº de pasadas");
        for (a, b) in r1.strategies.iter().zip(r2.strategies.iter()) {
            assert_eq!(a.params, b.params, "params idénticos");
            assert_eq!(a.tmpl, b.tmpl);
            assert_eq!(a.result.metrics.profit_factor, b.result.metrics.profit_factor);
        }
    }

    #[test]
    fn build_respeta_los_filtros_por_cualquier_metrica() {
        let bars = serie(800);
        let cfg = EngineCfg::default();
        let mut bcfg = BuildConfig::default();
        bcfg.n_target = 10;
        bcfg.n_iterations = 600;
        bcfg.template_id = 1;
        bcfg.filters = vec![
            MetricFilter::new("profitFactor", ">=", 1.0),
            MetricFilter::new("maxDD", "<=", 20.0),
        ];

        let out = build(&bars, &cfg, &bcfg, &SilentReporter);
        for s in out.strategies.iter() {
            assert!(s.result.metrics.profit_factor >= 1.0);
            assert!(s.result.metrics.max_dd <= 20.0, "DD {} > 20", s.result.metrics.max_dd);
            assert!(s.result.metrics.n_trades >= bcfg.min_trades);
        }
        assert!(out.strategies.len() as u32 <= bcfg.n_target);
    }

    #[test]
    fn un_filtro_por_sharpe_tambien_se_respeta() {
        let bars = serie(800);
        let cfg = EngineCfg::default();
        let mut bcfg = BuildConfig::default();
        bcfg.n_target = 6;
        bcfg.n_iterations = 600;
        bcfg.template_id = 1;
        bcfg.filters = vec![MetricFilter::new("sharpe", ">=", 0.5)];

        let out = build(&bars, &cfg, &bcfg, &SilentReporter);
        for s in out.strategies.iter() {
            assert!(s.result.metrics.sharpe >= 0.5, "sharpe {}", s.result.metrics.sharpe);
        }
    }

    #[test]
    fn build_resume_el_objetivo_y_cuantos_candidatos_bloqueo_cada_filtro() {
        let bars = serie(800);
        let cfg = EngineCfg::default();
        let mut bcfg = BuildConfig::default();
        bcfg.n_target = 10;
        bcfg.n_iterations = 200;
        bcfg.template_id = 1;
        bcfg.min_trades = 10_000;
        bcfg.por_robustez = false;
        bcfg.filters = vec![
            MetricFilter::new("profitFactor", ">=", 1_000_000_000.0),
            MetricFilter::new("maxDD", "<=", -1.0),
        ];

        let outcome = build(&bars, &cfg, &bcfg, &SilentReporter);

        assert!(outcome.strategies.is_empty());
        assert!(outcome.summary.contains("Evaluación base:"));
        assert!(outcome.summary.contains("Mínimo de operaciones (< 10000)"));
        assert!(outcome.summary.contains("Filtro Profit factor >= 1000000000"));
        assert!(outcome.summary.contains("Filtro Drawdown máximo (%) <= -1"));
        assert!(outcome.summary.contains("pueden solaparse"));
        assert!(outcome.summary.contains("Mejores métricas observadas en entrenamiento:"));
        assert!(outcome.summary.contains("No se alcanzó el objetivo de 10 estrategias"));
    }

    #[test]
    fn la_busqueda_sigue_explorando_desde_las_mejores_candidatas_no_calificadas() {
        let elite = GenStrat {
            tmpl: Template::MaCross,
            params: [8.0, 22.0, 0.0],
            direction: Direction::Long,
            name: "elite".into(),
            result: BacktestOutput {
                metrics: Metrics { profit_factor: 1.15, n_trades: 250, ..Default::default() },
                ..Default::default()
            },
            robust: Robustness::default(),
        };
        let bcfg = BuildConfig {
            min_trades: 300,
            filters: vec![MetricFilter::new("profitFactor", ">=", 1.2)],
            ..Default::default()
        };

        assert!(base_filter_rank(&elite, &bcfg).0 < 2);
        let next = next_generation(0, 1, &[], &[elite]);

        assert_eq!(next[1], (Template::MaCross, Direction::Long, mutate([8.0, 22.0, 0.0], 0.18, 1)));
        assert_eq!(next[0], (Template::MaCross, Direction::Long, mutate(Template::MaCross.default_params(), 0.18, 0)));
        assert_eq!(next[2], (Template::MaCross, Direction::Long, mutate(Template::MaCross.default_params(), 0.18, 2)));
        // la población explora venta: hay semillas short y la mutación gira alguna
        assert!(next.iter().any(|(_, d, _)| *d == Direction::Short));
    }

    #[test]
    fn las_elites_priorizan_candidatos_mas_cercanos_a_los_filtros() {
        let candidate = |profit_factor| GenStrat {
            tmpl: Template::MaCross,
            params: [10.0, 30.0, 0.0],
            direction: Direction::Long,
            name: "candidate".into(),
            result: BacktestOutput {
                metrics: Metrics { profit_factor, n_trades: 300, ..Default::default() },
                ..Default::default()
            },
            robust: Robustness::default(),
        };
        let bcfg = BuildConfig {
            min_trades: 300,
            filters: vec![MetricFilter::new("profitFactor", ">=", 1.2)],
            ..Default::default()
        };
        let near = base_filter_rank(&candidate(1.1), &bcfg);
        let far = base_filter_rank(&candidate(0.5), &bcfg);

        assert!(near.0 == far.0);
        assert!(near.1 > far.1);
    }

    #[test]
    fn por_robustez_las_estrategias_vienen_ordenadas_por_score() {
        let bars = serie(800);
        let cfg = EngineCfg::default();
        let mut bcfg = BuildConfig::default();
        bcfg.n_target = 8;
        bcfg.n_iterations = 1200;
        bcfg.template_id = 1;
        bcfg.filters = vec![MetricFilter::new("profitFactor", ">=", 0.9)];
        bcfg.por_robustez = true;

        let out = build(&bars, &cfg, &bcfg, &SilentReporter);
        // El modo estricto puede devolver cero: nunca debe incluir una candidata
        // que no haya superado cada criterio.
        for s in out.strategies.iter() {
            assert!(s.robust.calificado, "candidato no calificado: {}", s.name);
            assert!(s.robust.wfe <= 150.0 && s.robust.mc_survival >= 0.0);
            assert!(s.robust.mc_survival <= 100.0);
        }
        // y van ordenadas de mas a menos score
        for w in out.strategies.windows(2) {
            assert!(
                w[0].robust.score >= w[1].robust.score,
                "orden roto: {} vs {}",
                w[0].robust.score,
                w[1].robust.score
            );
        }
        // todas llevan el score avanzado (SPP + perfil).
        for s in out.strategies.iter() {
            assert!(s.robust.avanzado, "falta el score avanzado en {}", s.name);
        }
    }

    #[test]
    fn sin_robustez_se_ordena_por_profit_factor() {
        let bars = serie(800);
        let cfg = EngineCfg::default();
        let mut bcfg = BuildConfig::default();
        bcfg.n_target = 8;
        bcfg.n_iterations = 1200;
        bcfg.template_id = 1;
        bcfg.filters = vec![MetricFilter::new("profitFactor", ">=", 0.9)];
        bcfg.por_robustez = false;

        let out = build(&bars, &cfg, &bcfg, &SilentReporter);
        for w in out.strategies.windows(2) {
            assert!(
                w[0].result.metrics.profit_factor >= w[1].result.metrics.profit_factor,
                "orden por PF roto"
            );
        }
    }

    #[test]
    fn mutate_mismo_seed_mismos_params() {
        let base = [14.0, 45.0, 2.0];
        assert_eq!(mutate(base, 0.2, 42), mutate(base, 0.2, 42));
        assert_ne!(mutate(base, 0.2, 42), mutate(base, 0.2, 43));
    }
}
