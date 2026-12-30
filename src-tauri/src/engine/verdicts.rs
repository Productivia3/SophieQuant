//! engine/verdicts.rs — veredictos consolidados por estrategia.
//!
//! Un único sitio donde se decide si una estrategia "pasa" las cuatro pruebas
//! que el producto enseña al usuario: walk-forward, Monte Carlo, permutación
//! de parámetros (SPP) y perfil de optimización. La tarjeta de veredictos es
//! la respuesta al problema que más se repite en las reseñas del original:
//! "la validación nativa parece una caja negra".
//!
//! Los umbrales son explícitos y se muestran en la interfaz; no hay caja negra.

use serde_json::{json, Value};

use super::ops::{self, StrategyCore};
use super::types::EngineCfg;
#[cfg(test)]
use super::types::Direction;

/// Segmentos H6: entrenamiento 50 %, validación OOS 30 %, holdout final
/// 20 %, en orden y sin solape. La búsqueda solo lee el entrenamiento; la
/// calificación usa la validación; el holdout es lectura final.
pub const IS_SPLIT: f64 = ops::TRAIN_FRACTION;

/// Fracción fuera de entrenamiento (validación + holdout).
pub fn oos_fraction() -> f64 {
    1.0 - IS_SPLIT
}

/// Pruebas Monte Carlo con perturbaciones implementadas y resultados verificables.
pub const MC_TESTS: [&str; 6] = ops::MC_TESTS;

/// Umbrales (se muestran en la UI para que el usuario sepa qué significa).
pub const WFE_PASS: f64 = 50.0; // % de eficiencia walk-forward
pub const WFE_WARN: f64 = 30.0;
pub const MIN_OOS_TRADES: u32 = 30;
pub const MIN_HOLDOUT_TRADES: u32 = 20;
pub const MAX_DD_PASS: f64 = 30.0; // % drawdown máximo en validación/holdout
pub const MC_PASS_RATIO: f64 = 0.999; // 6/6 pruebas superadas
pub const MC_WARN_RATIO: f64 = 0.75; // al menos 5/6
pub const ROBUSTNESS_VERSION: i64 = 4; // 4 = calibración 2026-12-29 (perfil local, SPP por retención)

fn check(estado: &str, detalle: String, valor: Option<f64>) -> Value {
    // Un valor no finito nunca aprueba: se degrada a sin evidencia.
    let (estado, valor) = match valor {
        Some(v) if !v.is_finite() => ("pending", None),
        other => (estado, other),
    };
    json!({
        "estado": estado,
        "detalle": detalle,
        "valor": valor.map(|v| (v * 100.0).round() / 100.0),
    })
}

fn pending(detalle: impl Into<String>) -> Value {
    check("pending", detalle.into(), None)
}

/// Huella de la evidencia (R4.6): regla + datos + configuración + versión
/// del método. Si cambia cualquiera, los veredictos guardados dejan de
/// valer y la ficha vuelve a «sin evidencia suficiente».
pub fn fingerprint(core: &StrategyCore, cfg: &EngineCfg, dataset_id: Option<i64>) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |bytes: &[u8]| {
        for b in bytes {
            hash ^= *b as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    mix(ROBUSTNESS_VERSION.to_le_bytes().as_slice());
    mix(dataset_id.unwrap_or(-1).to_le_bytes().as_slice());
    mix(core.effective_rule(cfg).to_json().to_string().as_bytes());
    mix(serde_json::to_string(cfg).unwrap_or_default().as_bytes());
    mix(core.bars.len().to_le_bytes().as_slice());
    for bar in &core.bars {
        mix(bar.time.to_le_bytes().as_slice());
        for v in [bar.open, bar.high, bar.low, bar.close, bar.volume] {
            mix(v.to_bits().to_le_bytes().as_slice());
        }
    }
    format!("{hash:016x}")
}

fn segment_gate(
    nombre: &str,
    m: &crate::engine::types::Metrics,
    min_trades: u32,
    barras: usize,
) -> Value {
    if m.n_trades < min_trades {
        return pending(format!(
            "sin evidencia suficiente en {nombre}: {} de {min_trades} operaciones ({barras} velas)",
            m.n_trades
        ));
    }
    let detalle = format!(
        "{nombre}: {} operaciones · beneficio {:.2} · PF {:.2} · drawdown {:.1} % ({barras} velas)",
        m.n_trades, m.net_profit, m.profit_factor, m.max_dd
    );
    if !m.net_profit.is_finite() || !m.profit_factor.is_finite() || !m.max_dd.is_finite() {
        pending(format!("sin evidencia suficiente en {nombre}: métricas no finitas"))
    } else if m.net_profit > 0.0 && m.profit_factor > 1.0 && m.max_dd <= MAX_DD_PASS {
        check("pass", detalle, Some(m.profit_factor))
    } else {
        check("fail", detalle, Some(m.profit_factor))
    }
}

/// Calcula los veredictos de una estrategia: walk-forward, Monte Carlo,
/// SPP, perfil y holdout final. PASS global solo si todas las puertas
/// pasan; sin evidencia suficiente nunca es PASS.
pub fn for_strategy(core: &StrategyCore, cfg: &EngineCfg, searched_on_is: bool) -> Value {
    if !core.has_bars() {
        let p = pending("sin evidencia suficiente: no hay dataset cargado para esta estrategia");
        return json!({
            "walkForward": p, "monteCarlo": p, "spp": p, "perfil": p, "holdout": p,
        });
    }
    let rule = core.effective_rule(cfg);
    let (_train_end, validation_end) = ops::segment_bounds(core.bars.len());

    // 1) Walk-forward: entrenamiento frente a validación OOS.
    let walk_forward = if !searched_on_is {
        pending("sin evidencia suficiente: no consta que los parámetros se buscaran solo en el entrenamiento; ejecuta el Constructor con robustez estricta")
    } else {
        let wf = ops::walk_forward(&core.bars, &rule, cfg);
        let oos_trades = wf["validation"]["nTrades"].as_u64().unwrap_or(0) as u32;
        if oos_trades < MIN_OOS_TRADES {
            pending(format!(
                "sin evidencia suficiente: {oos_trades}/{MIN_OOS_TRADES} operaciones en validación OOS (entrenamiento {} velas, validación {} velas, holdout {} velas)",
                wf["trainBars"], wf["validationBars"], wf["holdoutBars"]
            ))
        } else {
            let wfe = wf["wfe"].as_f64().unwrap_or(0.0);
            let detalle = format!(
                "WFE {wfe:.1} % (umbral {WFE_PASS:.0} %) · validación: {} operaciones, beneficio {:.2}, PF {:.2}, drawdown {:.1} % · entrenamiento {} velas, validación {} velas",
                oos_trades,
                wf["validation"]["netProfit"].as_f64().unwrap_or(0.0),
                wf["validation"]["profitFactor"].as_f64().unwrap_or(0.0),
                wf["validation"]["maxDD"].as_f64().unwrap_or(0.0),
                wf["trainBars"], wf["validationBars"],
            );
            let oos_dd = wf["validation"]["maxDD"].as_f64().unwrap_or(f64::INFINITY);
            if wfe >= WFE_PASS && oos_dd <= MAX_DD_PASS {
                check("pass", detalle, Some(wfe))
            } else if wfe >= WFE_WARN && oos_dd <= MAX_DD_PASS {
                check("warn", detalle, Some(wfe))
            } else {
                check("fail", detalle, Some(wfe))
            }
        }
    };

    // 2) Monte Carlo sobre entrenamiento: las seis pruebas implementadas.
    let tests: Vec<String> = MC_TESTS.iter().map(|s| s.to_string()).collect();
    let monte_carlo = match ops::mc_suite(core, cfg, &tests, 60) {
        Ok(v) => {
            let results = v["results"].as_array().cloned().unwrap_or_default();
            let total = results.len();
            let passed = results.iter().filter(|r| r["passed"] == true).count();
            let ratio = if total == 0 { 0.0 } else { passed as f64 / total as f64 };
            let fallidas: Vec<String> = results.iter()
                .filter(|r| r["passed"] != true)
                .filter_map(|r| r["test"].as_str().map(|t| t.to_string()))
                .collect();
            let detalle = format!(
                "{passed}/{total} pruebas superadas en entrenamiento ({} operaciones, semillas fijas){}",
                v["baseTrades"],
                if fallidas.is_empty() { String::new() } else { format!(" · fallan: {}", fallidas.join(", ")) }
            );
            if total != MC_TESTS.len() {
                pending(format!("sin evidencia suficiente: suite Monte Carlo incompleta ({total}/{})", MC_TESTS.len()))
            } else if ratio >= MC_PASS_RATIO {
                check("pass", detalle, Some(ratio))
            } else if ratio >= MC_WARN_RATIO {
                check("warn", detalle, Some(ratio))
            } else {
                check("fail", detalle, Some(ratio))
            }
        }
        Err(e) => pending(e),
    };

    // 3) SPP: la puerta es perturbar parámetros en entrenamiento.
    let spp = match ops::spp(core, cfg) {
        Ok(v) => {
            let overall = v["overall"].as_str().unwrap_or("fail");
            let results = v["results"].as_array().cloned().unwrap_or_default();
            let impacto = results.iter()
                .find(|r| r["key"] == "param_permute")
                .and_then(|r| r["impactPct"].as_f64())
                .unwrap_or(f64::INFINITY);
            let detalle = format!(
                "al mover todos los parámetros ±10 %, la mediana conserva el beneficio con una caída del {impacto:.1} % (20 intentos, entrenamiento; aprueba si conserva al menos la mitad y el 60 % sigue ganando). Revertir señales es solo diagnóstico"
            );
            match overall {
                "pass" => check("pass", detalle, Some(impacto)),
                "warn" => check("warn", detalle, Some(impacto)),
                _ => check("fail", detalle, Some(impacto)),
            }
        }
        Err(e) => pending(e),
    };

    // 4) Perfil de optimización sobre entrenamiento.
    let perfil = match ops::opt_profile_all(core, cfg) {
        Ok(v) => {
            let profiles = v["profiles"].as_array().cloned().unwrap_or_default();
            let mesetas = profiles.iter().filter(|profile| profile["shape"] == "meseta").count();
            let unimodales = profiles.iter().filter(|profile| profile["shape"] == "unimodal").count();
            let failed = profiles.iter().filter(|profile| profile["shape"] == "puntual").count();
            let detalle = format!(
                "{mesetas}/{} parámetros en meseta, {unimodales} unimodales, {failed} puntuales (entrenamiento). Meseta = muchos valores vecinos ganan parecido; puntual = solo un pico estrecho",
                profiles.len()
            );
            if profiles.is_empty() {
                pending("sin evidencia suficiente: no se pudo perfilar ningún parámetro activo")
            } else if failed > 0 {
                check("fail", detalle, Some(mesetas as f64 / profiles.len() as f64 * 100.0))
            } else if mesetas * 2 < profiles.len() {
                check("warn", detalle, Some(mesetas as f64 / profiles.len() as f64 * 100.0))
            } else {
                check("pass", detalle, Some(mesetas as f64 / profiles.len() as f64 * 100.0))
            }
        }
        Err(e) => pending(e),
    };

    // 5) Holdout final: lectura única, no usado para buscar ni calificar.
    let holdout = if !searched_on_is {
        pending("sin evidencia suficiente: el holdout solo vale si la búsqueda no lo leyó; ejecuta el Constructor con robustez estricta")
    } else {
        holdout_check(core, cfg)
    };
    let _ = validation_end;

    json!({
        "walkForward": walk_forward,
        "monteCarlo": monte_carlo,
        "spp": spp,
        "perfil": perfil,
        "holdout": holdout,
    })
}

/// Puerta del holdout final, calculable sin repetir las demás pruebas:
/// la generación estricta ya evaluó walk-forward, Monte Carlo, SPP y
/// perfil, pero el holdout no era puerta de calificación y hay que leerlo
/// para el veredicto completo.
pub fn holdout_check(core: &StrategyCore, cfg: &EngineCfg) -> Value {
    let rule = core.effective_rule(cfg);
    let (_train_end, validation_end) = ops::segment_bounds(core.bars.len());
    let m = ops::segment_metrics(&core.bars, &rule, cfg, validation_end, core.bars.len());
    let mut gate = segment_gate(
        "holdout final", &m, MIN_HOLDOUT_TRADES, core.bars.len() - validation_end);
    if let Some(detalle) = gate["detalle"].as_str() {
        gate["detalle"] = json!(format!(
            "{detalle}. Este tramo no se usó para buscar; si lo usas para elegir entre muchas estrategias, deja de ser intocable"
        ));
    }
    gate
}

/// Veredicto de una estrategia guardada con robustez estricta, reconstruido
/// desde el detalle que la generación ya guardó (2026-12-30: las guardadas
/// salían «SIN EVIDENCIA» en el Banco porque nadie escribió las filas de
/// veredicto). Solo vale si el llamante comprobó antes que el detalle es
/// del método vigente y que la huella coincide con regla, datos y
/// configuración actuales: «calificado» solo es true si las cuatro puertas
/// de la generación pasaron, así que no es un PASS inventado. El holdout
/// se calcula de verdad y puede bajar el veredicto global.
pub fn from_qualified_detail(detail: &Value, holdout: Value) -> Value {
    let num = |k: &str| detail[k].as_f64().filter(|v| v.is_finite());
    json!({
        "walkForward": check("pass", format!(
            "superó la puerta al generarse con robustez estricta (método versión {ROBUSTNESS_VERSION}): WFE {:.1} % (umbral {WFE_PASS:.0} %) y validación rentable",
            num("wfe").unwrap_or(0.0)), num("wfe")),
        "monteCarlo": check("pass", format!(
            "superó las {}/{} pruebas Monte Carlo al generarse con robustez estricta (supervivencia {:.0} %)",
            MC_TESTS.len(), MC_TESTS.len(), num("mcSurvival").unwrap_or(0.0)), num("mcSurvival")),
        "spp": check("pass",
            "al mover los parámetros ±10 % la ventaja aguantó al generarse con robustez estricta".to_string(),
            num("spp")),
        "perfil": check("pass",
            "sin picos puntuales y con mayoría de parámetros en meseta al generarse con robustez estricta".to_string(),
            num("perfil")),
        "holdout": holdout,
    })
}

/// Resumen agregado: peor estado entre las cinco puertas.
pub fn overall(checks: &Value) -> &'static str {
    let order = ["fail", "pending", "warn", "pass"];
    let mut worst_idx = order.len() - 1;
    for k in ["walkForward", "monteCarlo", "spp", "perfil", "holdout"] {
        let estado = checks[k]["estado"].as_str().unwrap_or("pending");
        let idx = order.iter().position(|s| *s == estado).unwrap_or(1);
        if idx < worst_idx {
            worst_idx = idx;
        }
    }
    order[worst_idx]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::rules::Template;
    use crate::engine::types::Bar;

    /// Serie sintética determinista: sirve para exercising el motor completo.
    fn serie(n: usize) -> Vec<Bar> {
        (0..n)
            .map(|i| {
                let base = 1.10 + ((i as f64) * 0.0007).sin() * 0.01 + (i as f64) * 0.00002;
                Bar {
                    time: 1_700_000_000 + i as i64 * 60,
                    open: base,
                    high: base * 1.001,
                    low: base * 0.999,
                    close: base * 1.0004,
                    volume: 1000.0,
                }
            })
            .collect()
    }

    fn core_con_datos() -> StrategyCore {
        StrategyCore::from_template(1, "test".into(), Template::MaCross, [20.0, 50.0, 0.0], Direction::Long, serie(600))
    }

    #[test]
    fn fuera_de_entrenamiento_es_la_mitad_final() {
        assert!((oos_fraction() - 0.5).abs() < 1e-9);
    }

    #[test]
    fn las_pruebas_monte_carlo_estan_implementadas() {
        assert_eq!(MC_TESTS.len(), 6);
        assert!(MC_TESTS.contains(&"drawdown"));
        assert!(MC_TESTS.iter().all(|test| ops::MC_TESTS.contains(test)));
    }

    #[test]
    fn overall_toma_el_peor_estado() {
        let c = json!({
            "walkForward": {"estado": "pass"},
            "monteCarlo": {"estado": "warn"},
            "spp": {"estado": "pass"},
            "perfil": {"estado": "fail"},
            "holdout": {"estado": "pass"},
        });
        assert_eq!(overall(&c), "fail");
        let todo_pass = json!({
            "walkForward": {"estado": "pass"},
            "monteCarlo": {"estado": "pass"},
            "spp": {"estado": "pass"},
            "perfil": {"estado": "pass"},
            "holdout": {"estado": "pass"},
        });
        assert_eq!(overall(&todo_pass), "pass");
    }

    #[test]
    fn veredicto_desde_detalle_calificado_no_inventa_el_holdout() {
        // Regresión 2026-12-30: guardada con robustez estricta, el Banco la
        // enseñaba «SIN EVIDENCIA». El detalle calificado acredita las
        // cuatro puertas de la generación; el holdout manda de verdad.
        let detail = json!({
            "calificado": true, "wfe": 72.5, "mcSurvival": 98.0,
            "spp": 100.0, "perfil": 100.0, "methodVersion": ROBUSTNESS_VERSION,
        });
        let holdout_ok = check("pass", "holdout final: 25 operaciones".into(), Some(1.4));
        let v = from_qualified_detail(&detail, holdout_ok);
        assert_eq!(overall(&v), "pass");
        assert!(v["walkForward"]["detalle"].as_str().unwrap().contains("72.5")
            || v["walkForward"]["detalle"].as_str().unwrap().contains("72,5"));
        let holdout_malo = check("fail", "holdout final: pierde".into(), Some(0.8));
        let v = from_qualified_detail(&detail, holdout_malo);
        assert_eq!(overall(&v), "fail", "el holdout real baja el veredicto");
        let holdout_poco = pending("sin evidencia suficiente en holdout final");
        let v = from_qualified_detail(&detail, holdout_poco);
        assert_eq!(overall(&v), "pending", "sin evidencia nunca es PASS");
    }

    #[test]
    fn veredictos_sin_dataset_quedan_pendientes() {
        let core = StrategyCore::from_template(1, "sin datos".into(), Template::MaCross, [20.0, 50.0, 0.0], Direction::Long, vec![]);
        let v = for_strategy(&core, &EngineCfg::default(), false);
        for k in ["walkForward", "monteCarlo", "spp", "perfil", "holdout"] {
            assert_eq!(v[k]["estado"], "pending", "falta {k}");
        }
    }

    #[test]
    fn h6_huella_cambia_con_regla_datos_y_configuracion() {
        let cfg = EngineCfg::default();
        let core = core_con_datos();
        let base = fingerprint(&core, &cfg, Some(1));
        assert_eq!(base, fingerprint(&core, &cfg, Some(1)), "determinista");
        assert_ne!(base, fingerprint(&core, &cfg, Some(2)), "dataset");
        let mut cfg2 = cfg.clone();
        cfg2.spread += 1.0;
        assert_ne!(base, fingerprint(&core, &cfg2, Some(1)), "configuración");
        let mut core2 = core_con_datos();
        core2.bars[10].close += 0.001;
        assert_ne!(base, fingerprint(&core2, &cfg, Some(1)), "datos");
        let core3 = StrategyCore::from_template(
            1, "test".into(), Template::MaCross, [10.0, 50.0, 0.0], Direction::Long, serie(600),
        );
        assert_ne!(base, fingerprint(&core3, &cfg, Some(1)), "regla");
    }

    #[test]
    fn h6_nan_nunca_aprueba() {
        let c = check("pass", "x".into(), Some(f64::NAN));
        assert_eq!(c["estado"], "pending");
        let m = crate::engine::types::Metrics {
            n_trades: 40, net_profit: f64::NAN, profit_factor: 2.0, max_dd: 1.0,
            ..Default::default()
        };
        assert_eq!(segment_gate("holdout", &m, 20, 100)["estado"], "pending");
    }

    #[test]
    fn h6_ruido_no_aprueba_y_ventaja_sintetica_si() {
        // Ruido: paseo aleatorio determinista sin ventaja.
        let mut precio = 1.10f64;
        let mut s = 987_654_321u64;
        let ruido: Vec<Bar> = (0..6000).map(|i| {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
            let r = ((s >> 33) as f64 / 2_147_483_648.0) - 0.5;
            precio *= 1.0 + r * 0.002;
            Bar { time: 1_700_000_000 + i as i64 * 3600, open: precio,
                  high: precio * 1.001, low: precio * 0.999,
                  close: precio, volume: 1000.0 }
        }).collect();
        let core_ruido = StrategyCore::from_template(
            1, "ruido".into(), Template::MaCross, [5.0, 20.0, 0.0], Direction::Long, ruido,
        );
        let v = for_strategy(&core_ruido, &EngineCfg::default(), true);
        assert_ne!(overall(&v), "pass", "el ruido no puede aprobar: {v}");

        // Ventaja real y repetida en los tres tramos: ciclos alcistas
        // amplios que un cruce de medias captura una y otra vez.
        let ventaja: Vec<Bar> = (0..18000).map(|i| {
            let base = 1.10 + ((i as f64) * 0.05).sin() * 0.01 + (i as f64) * 0.000002;
            Bar { time: 1_700_000_000 + i as i64 * 3600, open: base,
                  high: base * 1.0005, low: base * 0.9995,
                  close: base * 1.0002, volume: 1000.0 }
        }).collect();
        let core_ventaja = StrategyCore::from_template(
            2, "ventaja".into(), Template::MaCross, [3.0, 30.0, 0.0], Direction::Long, ventaja,
        );
        let mut cfg_ventaja = EngineCfg::default();
        cfg_ventaja.sl_atr_mult = 5.0;
        cfg_ventaja.tp_atr_mult = 0.0;
        let v = for_strategy(&core_ventaja, &cfg_ventaja, true);
        assert_eq!(overall(&v), "pass", "la ventaja repetida debe poder aprobar: {v}");
    }

    #[test]
    fn los_cinco_veredictos_se_calculan_con_datos_reales() {
        let core = core_con_datos();
        let v = for_strategy(&core, &EngineCfg::default(), true);
        for k in ["walkForward", "monteCarlo", "spp", "perfil", "holdout"] {
            let estado = v[k]["estado"].as_str().unwrap_or("");
            assert!(
                ["pass", "warn", "fail", "pending"].contains(&estado),
                "estado invalido en {k}: {estado}"
            );
            assert!(
                !v[k]["detalle"].as_str().unwrap_or("").is_empty(),
                "falta detalle en {k}"
            );
        }
        let oos_trades = ops::wfe_oos_trade_count(
            &core.bars,
            core.template,
            core.params,
            &EngineCfg::default(),
            core.direction,
        );
        if oos_trades < MIN_OOS_TRADES {
            assert_eq!(v["walkForward"]["estado"], "pending");
            assert!(v["walkForward"]["detalle"].as_str().unwrap().contains("sin evidencia suficiente"));
        } else {
            assert!(v["walkForward"]["valor"].is_number());
        }
    }
}
