//! commands.rs — comandos Tauri. Contrato exacto de replica/architecture.md,
//! consumido por src/lib/api.ts (camelCase en Payloads con serde).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;
use rusqlite::{params as q, Connection, OptionalExtension};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::engine::datastore::{self, Qfn};
use crate::engine::tick_backtest::{self, TickBacktester};
use crate::engine::ticks::{self, TickImportReport, TickStoreWriter};
use crate::engine::genetic::{self, BuildConfig, BuildReporter};
use crate::engine::rule::{Rule, MAX_ENTRY_CONDITIONS};
use crate::engine::rules::Template;
use crate::engine::types::{Bar, Direction, EngineCfg};
use crate::export::{self, Platform};

pub struct AppState {
    pub db: Mutex<Connection>,
    pub db_path: String,
}

pub static CANCEL_BUILD: AtomicBool = AtomicBool::new(false);

fn now_ts() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) }

/// Resumen de la regla común para la interfaz: condiciones en español con
/// su contador N de 3. Una estrategia antigua de plantilla se presenta
/// como su regla de 1 condición; una guardada inválida trae su error.
fn rule_json(logic: Option<&str>, params: Option<&str>, template_id: Option<i64>,
             direction: Direction) -> serde_json::Value {
    match Rule::from_saved(logic, params, template_id, direction, None) {
        Ok(rule) => serde_json::json!({
            "direction": rule.direction.as_str(),
            "summary": rule.summary_name(),
            "nConditions": rule.conditions.len(),
            "maxConditions": MAX_ENTRY_CONDITIONS,
            "conditions": rule.conditions.iter().map(|c| serde_json::json!({
                "kind": c.kind_key(),
                "label": c.label_es(),
                "description": c.description_es(),
                "params": c.numeric_params(),
                "condition": serde_json::to_value(c).unwrap_or(serde_json::Value::Null),
            })).collect::<Vec<_>>(),
            "exit": {
                "slAtrMult": rule.exit.sl_atr_mult,
                "tpAtrMult": rule.exit.tp_atr_mult,
                "trailingAtrMult": rule.exit.trailing_atr_mult,
            },
            "rule": serde_json::to_value(&rule).unwrap_or(serde_json::Value::Null),
        }),
        Err(e) => serde_json::json!({ "error": e }),
    }
}

// ── helpers DB ──────────────────────────────────────────────────────

pub fn seed_symbols(db: &Connection) -> rusqlite::Result<()> {
    let have: Option<i64> = db
        .query_row("select count(*) from symbols", [], |r| r.get(0)).ok();
    if have.unwrap_or(0) > 0 { return Ok(()) }
    db.execute_batch(r#"
      insert into symbols (name, asset_class, exchange, tick_size, pip_size, commission,
                           contract_size, swap_long, swap_short,
                           spread_asia, spread_london, spread_ny) values
        ('EURUSD','forex',null,0.00001,0.0001,0.0,100000,0.0,0.0, 0.7, 1.0, 1.3),
        ('GBPUSD','forex',null,0.00001,0.0001,0.0,100000,0.0,0.0, 0.9, 1.2, 1.5),
        ('USDJPY','forex',null,0.001,0.01,0.0,100000,0.0,0.0, 0.7, 1.0, 1.3);"#)?;
    Ok(())
}

pub fn seed_templates(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(r#"
      insert or ignore into strategy_templates (id, name, source, logic) values
        (1,'Cruce de medias','built_in','{"template":"ma_cross"}'),
        (2,'Reversión osciladora','built_in','{"template":"rsi_reversion"}'),
        (3,'Ruptura con filtro de tendencia','built_in','{"template":"atr_breakout"}');"#)?;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SymbolRow { pub id: i64, pub name: String, pub asset_class: String, pub pip_size: f64 }

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataFileRow {
    pub id: i64, pub symbol_id: i64, pub timeframe: String,
    pub storage_kind: String, pub compressed_bytes: i64, pub n_bars: i64,
    /// Ticks del dataset (0 en datasets de velas).
    pub n_ticks: i64,
    /// Nombre del fichero original importado, si se conoce.
    pub source_name: Option<String>,
    pub date_from: Option<i64>, pub date_to: Option<i64>, pub status: String, pub created_at: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateRow {
    pub id: i64, pub name: String, pub source: String,
}

// ── data manager ────────────────────────────────────────────────────

/// Metricas por las que se puede filtrar y pesos del score de robustez.
/// La UI los pide aqui: no hay lista de metricas duplicada en el front.
#[tauri::command]
pub fn list_build_metrics() -> Result<serde_json::Value, String> {
    let metrics: Vec<serde_json::Value> = crate::engine::robust::METRICAS
        .iter()
        .map(|(key, label, _)| serde_json::json!({ "key": key, "label": label }))
        .collect();
    let pesos: Vec<serde_json::Value> = crate::engine::robust::PESOS_AVANZADO
        .iter()
        .map(|(key, peso, desc)| serde_json::json!({ "key": key, "peso": peso, "desc": desc }))
        .collect();
    Ok(serde_json::json!({ "metrics": metrics, "pesos": pesos }))
}

/// Configuracion del motor a partir de un **simbolo** (para la build, que aun
/// no tiene estrategia).
fn cfg_for_symbol_id(db: &Connection, symbol_id: i64) -> EngineCfg {
    let mut cfg = EngineCfg::default();
    let fila: Option<(f64, f64, f64, f64, f64, f64, Option<f64>, Option<f64>, Option<f64>)> = db
        .query_row(
            "select tick_size, pip_size, commission, contract_size, swap_long, swap_short,
                    spread_asia, spread_london, spread_ny
             from symbols where id = ?1",
            q![symbol_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)),
        )
        .optional()
        .unwrap_or(None);
    if let Some((tick, pip, comision, contrato, swap_l, swap_s, asia, london, ny)) = fila {
        cfg.tick_size = tick;
        cfg.pip_size = pip;
        cfg.commission_per_lot = comision;
        cfg.contract_size = contrato;
        cfg.swap_long = swap_l;
        cfg.swap_short = swap_s;
        cfg.spread_asia = asia;
        cfg.spread_london = london;
        cfg.spread_ny = ny;
    }
    cfg
}

/// Configuracion del motor **de la estrategia**, tomada de su simbolo.
///
/// Antes el motor usaba siempre `EngineCfg::default()`: pip 0,0001 y 1 lote =
/// 100 000 unidades para todo. Eso hacia que en USDJPY el spread se aplicara
/// 100 veces menor de lo real y que en futuros o acciones el P&L fuera erroneo.
/// Ahora se leen los metadatos del simbolo (tick, pip, comision, contract size,
/// swaps y spreads por sesion) y se combinan con lo que si es de la estrategia
/// (balance, lotes, gestion de salida).
fn cfg_for_symbol(db: &Connection, strategy_id: i64) -> EngineCfg {
    let mut cfg = EngineCfg::default();
    // lo guardado en la ultima corrida (balance, lotes, stop/objetivo)
    let engine_guardado: Option<String> = db
        .query_row(
            "select engine_cfg from backtest_runs where strategy_id = ?1 and mode = 'bars' order by id desc limit 1",
            q![strategy_id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
        .unwrap_or(None)
        .flatten();
    if let Some(s) = engine_guardado {
        if let Ok(guardado) = serde_json::from_str::<EngineCfg>(&s) {
            cfg.initial_balance = guardado.initial_balance;
            cfg.fixed_lots = guardado.fixed_lots;
            cfg.slippage = guardado.slippage;
            cfg.sl_atr_mult = guardado.sl_atr_mult;
            cfg.tp_atr_mult = guardado.tp_atr_mult;
            cfg.trailing_atr_mult = guardado.trailing_atr_mult;
            cfg.tp_atr_mult = guardado.tp_atr_mult;
        }
    }
    // y ahora los datos de mercado del simbolo
    let sym: Option<i64> = db
        .query_row(
            "select symbol_id from strategies where id = ?1",
            q![strategy_id],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);
    if let Some(sym) = sym {
        let fila: Option<(f64, f64, f64, f64, f64, f64, Option<f64>, Option<f64>, Option<f64>)> = db
            .query_row(
                "select tick_size, pip_size, commission, contract_size, swap_long, swap_short,
                        spread_asia, spread_london, spread_ny
                 from symbols where id = ?1",
                q![sym],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)),
            )
            .optional()
            .unwrap_or(None);
        if let Some((tick, pip, comision, contrato, swap_l, swap_s, asia, london, ny)) = fila {
            cfg.tick_size = tick;
            cfg.pip_size = pip;
            cfg.commission_per_lot = comision;
            cfg.contract_size = contrato;
            cfg.swap_long = swap_l;
            cfg.swap_short = swap_s;
            cfg.spread_asia = asia;
            cfg.spread_london = london;
            cfg.spread_ny = ny;
            // si no hay spreads por sesion, el spread guardado manda
            if asia.is_none() && london.is_none() && ny.is_none() {
                // se mantiene el spread de la configuracion guardada
            }
        }
    }
    cfg
}

/// Metadatos de mercado de un simbolo (los que el motor usa de verdad).
#[tauri::command]
pub fn get_symbol_meta(state: State<AppState>) -> Result<serde_json::Value, String> {
    let db = state.db.lock();
    let mut stmt = db
        .prepare(
            "select id, name, asset_class, tick_size, pip_size, commission, contract_size,
                    swap_long, swap_short, spread_asia, spread_london, spread_ny
             from symbols order by name")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(serde_json::json!({
                "id": r.get::<_, i64>(0)?,
                "name": r.get::<_, String>(1)?,
                "assetClass": r.get::<_, String>(2)?,
                "tickSize": r.get::<_, f64>(3)?,
                "pipSize": r.get::<_, f64>(4)?,
                "commission": r.get::<_, f64>(5)?,
                "contractSize": r.get::<_, f64>(6)?,
                "swapLong": r.get::<_, f64>(7)?,
                "swapShort": r.get::<_, f64>(8)?,
                "spreadAsia": r.get::<_, Option<f64>>(9)?,
                "spreadLondon": r.get::<_, Option<f64>>(10)?,
                "spreadNy": r.get::<_, Option<f64>>(11)?,
            }))
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(serde_json::json!({ "symbols": out }))
}

/// Actualiza los metadatos de mercado de un simbolo.
///
/// Es imprescindible poder editarlos: los swaps del broker cambian cada semana
/// y el spread depende de la sesion y del momento.
#[tauri::command]
pub fn update_symbol_meta(
    state: State<AppState>,
    symbol_id: i64,
    tick_size: Option<f64>,
    pip_size: Option<f64>,
    commission: Option<f64>,
    contract_size: Option<f64>,
    swap_long: Option<f64>,
    swap_short: Option<f64>,
    spread_asia: Option<f64>,
    spread_london: Option<f64>,
    spread_ny: Option<f64>,
) -> Result<serde_json::Value, String> {
    let db = state.db.lock();
    db.execute(
        "update symbols set
            tick_size = coalesce(?2, tick_size),
            pip_size = coalesce(?3, pip_size),
            commission = coalesce(?4, commission),
            contract_size = coalesce(?5, contract_size),
            swap_long = coalesce(?6, swap_long),
            swap_short = coalesce(?7, swap_short),
            spread_asia = ?8,
            spread_london = ?9,
            spread_ny = ?10
         where id = ?1",
        q![symbol_id, tick_size, pip_size, commission, contract_size, swap_long, swap_short,
           spread_asia, spread_london, spread_ny],
    )
    .map_err(|e| e.to_string())?;
    Ok(serde_json::json!({ "ok": true }))
}

#[tauri::command]
pub fn list_symbols(state: State<AppState>) -> Result<Vec<SymbolRow>, String> {
    let db = state.db.lock();
    seed_symbols(&db).map_err(|e| e.to_string())?;
    let mut st = db.prepare("select id, name, asset_class, pip_size from symbols order by name").map_err(|e| e.to_string())?;
    let rows = st.query_map([], |r| {
        Ok(SymbolRow { id: r.get(0)?, name: r.get(1)?, asset_class: r.get(2)?, pip_size: r.get(3)? })
    }).map_err(|e| e.to_string())?
    .collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    Ok(rows)
}

#[tauri::command]
pub fn list_data_files(state: State<AppState>) -> Result<Vec<DataFileRow>, String> {
    let db = state.db.lock();
    let mut st = db.prepare(
        "select id, symbol_id, timeframe, storage_kind, compressed_bytes, n_bars, n_ticks, source_name, date_from, date_to, status, created_at
         from data_files order by id").map_err(|e| e.to_string())?;
    let rows = st.query_map([], |r| {
        Ok(DataFileRow {
            id: r.get(0)?, symbol_id: r.get(1)?, timeframe: r.get(2)?,
            storage_kind: r.get(3)?, compressed_bytes: r.get(4)?, n_bars: r.get(5)?,
            n_ticks: r.get(6)?, source_name: r.get(7)?,
            date_from: r.get(8)?, date_to: r.get(9)?, status: r.get(10)?, created_at: r.get(11)?,
        })
    }).map_err(|e| e.to_string())?
    .collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    Ok(rows)
}

#[tauri::command]
pub fn import_data_csv(
    app: AppHandle, state: State<AppState>, symbol_id: i64,
    timeframe: Option<String>, path: String,
) -> Result<serde_json::Value, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).ok();
    let db = state.db.lock();
    let (dataset, calidad) = import_csv_registered(
        &db, &dir, symbol_id, timeframe.as_deref(), std::path::Path::new(&path))?;
    Ok(serde_json::json!({ "dataset": dataset, "calidad": calidad }))
}


/// Elimina un dataset importado: la fila y su copia local (.qfn/.sqt dentro
/// del directorio de datos de la app). El fichero original del usuario no
/// se toca nunca. Si hay corridas que dependen del dataset se bloquea con
/// el motivo: borrarlo dejaría estrategias sin el histórico con el que se
/// probaron y sus métricas sin origen.
#[tauri::command]
pub fn delete_data_file(
    app: AppHandle, state: State<AppState>, data_file_id: i64,
) -> Result<serde_json::Value, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let db = state.db.lock();
    delete_data_file_registered(&db, &dir, data_file_id)
}

/// Borrado sin Tauri, para poder testearlo.
pub fn delete_data_file_registered(
    db: &Connection, app_dir: &std::path::Path, data_file_id: i64,
) -> Result<serde_json::Value, String> {
    let fila: Option<(String, String, String)> = db
        .query_row(
            "select file_path, timeframe, storage_kind from data_files where id = ?1",
            q![data_file_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let (file_path, timeframe, storage_kind) =
        fila.ok_or_else(|| format!("dataset {data_file_id} no encontrado"))?;
    let (corridas, estrategias): (i64, i64) = db
        .query_row(
            "select count(*), count(distinct strategy_id) from backtest_runs where data_file_id = ?1",
            q![data_file_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| e.to_string())?;
    if corridas > 0 {
        return Err(format!(
            "no se puede eliminar: {estrategias} estrategia(s) tienen {corridas} corrida(s)              probadas con estos datos. Borrarlos dejaría esas métricas sin origen.              Si ya no quieres esas estrategias, elimínalas primero."
        ));
    }
    db.execute("delete from data_files where id = ?1", q![data_file_id])
        .map_err(|e| e.to_string())?;
    // Solo se borra la copia local si vive dentro del directorio de datos
    // de la app; una ruta fuera (el original del usuario) no se toca.
    let ruta = std::path::Path::new(&file_path);
    let dentro = ruta.canonicalize().ok()
        .zip(app_dir.canonicalize().ok())
        .map(|(ruta, dir)| ruta.starts_with(dir))
        .unwrap_or(false);
    let mut copia_borrada = false;
    if dentro {
        copia_borrada = std::fs::remove_file(ruta).is_ok();
    }
    Ok(serde_json::json!({
        "id": data_file_id,
        "timeframe": timeframe,
        "storageKind": storage_kind,
        "copiaLocalBorrada": copia_borrada,
    }))
}

/// Importa un CSV de mercado: lo lee, lo limpia, lo guarda como QFN y lo registra
/// en `data_files`. Funciona con cualquier simbolo y temporalidad.
///
/// Separada del comando para poder testearla sin Tauri.
pub fn import_csv_registered(
    db: &Connection,
    app_dir: &std::path::Path,
    symbol_id: i64,
    timeframe: Option<&str>,
    path: &std::path::Path,
) -> Result<(DataFileRow, serde_json::Value), String> {
    let (bars, report) = datastore::import_csv(path)?;
    // La temporalidad se detecta del propio fichero: pedirla al usuario
    // solo abría la puerta a etiquetar mal los datos (2026-12-28). Si el
    // llamante pasa una y la detección funciona, manda la detectada; la
    // pasada solo rescata ficheros donde no se puede detectar (p. ej.
    // velas mensuales o intervalos irregulares).
    let detectada = datastore::detectar_timeframe(&bars);
    let timeframe: &str = match (detectada, timeframe) {
        (Some(tf), _) => tf,
        (None, Some(tf)) if !tf.trim().is_empty() => tf,
        _ => return Err(
            "no se pudo detectar la temporalidad de las velas: los intervalos              entre barras no corresponden a m1, m5, m15, m30, h1, h4, d1 o w1.              Revisa que el fichero sea de velas con paso fijo (las mensuales              no se detectan porque los meses no duran lo mismo)."
                .to_string()),
    };
    let file_name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("dataset").to_string();
    let qfn_path = app_dir.join(format!("{file_name}_{timeframe}.qfn"));
    Qfn::write(&qfn_path, &bars).map_err(|e| e.to_string())?;
    // Tamaño real de la copia local: devolver 0 hacía que la tabla
    // enseñara «0,0 MB» con 42.698 barras importadas (2026-12-29).
    let bytes_locales = std::fs::metadata(&qfn_path).map(|m| m.len() as i64).unwrap_or(0);

    db.execute(
        "insert into data_files (symbol_id, timeframe, storage_kind, file_path, compressed_bytes, n_bars, date_from, date_to, status, created_at)
         values (?1, ?2, 'imported_csv', ?3, ?4, ?5, ?6, ?7, 'ready', ?8)
         on conflict do update set file_path = excluded.file_path,
            compressed_bytes = excluded.compressed_bytes, n_bars = excluded.n_bars,
            date_from = excluded.date_from, date_to = excluded.date_to, status = 'ready'",
        q![symbol_id, timeframe, qfn_path.to_string_lossy(),
           bytes_locales,
           report.n_bars, report.date_from, report.date_to, now_ts()],
    ).map_err(|e| e.to_string())?;
    let id = db.last_insert_rowid();
    let calidad = serde_json::json!({
        "nBars": report.n_bars,
        "timeframe": timeframe,
        "skipped": report.skipped,
        "skippedReasons": report.skipped_reasons,
        "dateFrom": report.date_from,
        "dateTo": report.date_to,
        "avisos": report.avisos,
        "huecos": report.huecos,
        "huecoMax": report.hueco_max,
        "sinVolumen": report.sin_volumen,
        "preciosIncoherentes": report.precios_incoherentes,
        "timestampsRepetidos": report.timestamps_repetidos,
        "limpio": report.avisos.len() == 1 && report.avisos[0].starts_with("sin avisos"),
    });
    Ok((
        DataFileRow {
            id, symbol_id, timeframe: timeframe.to_string(), storage_kind: "imported_csv".into(),
            compressed_bytes: bytes_locales, n_bars: report.n_bars, n_ticks: 0, source_name: None,
            date_from: Some(report.date_from), date_to: Some(report.date_to),
            status: "ready".into(), created_at: now_ts(),
        },
        calidad,
    ))
}


/// Progreso de la importación de ticks, emitido por el canal
/// "import-ticks-progress": un fichero de 1,43 GB parecía colgado porque
/// no decía nada (2026-12-28). Bytes leídos sobre el total del fichero.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ImportTicksProgress {
    bytes_read: u64,
    bytes_total: u64,
    ticks: u64,
    progress: f64,
}

/// Lector que cuenta los bytes que pasan, para el progreso exacto.
struct CountingReader<R: std::io::Read> {
    inner: R,
    bytes: std::sync::Arc<std::sync::atomic::AtomicU64>,
}
impl<R: std::io::Read> std::io::Read for CountingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.bytes.fetch_add(n as u64, std::sync::atomic::Ordering::Relaxed);
        Ok(n)
    }
}

/// Importa ticks exportados de MT5: los parsea en streaming, los guarda en
/// el formato local .sqt dentro del directorio de datos de la app y registra
/// el dataset. El fichero original no se altera ni se copia a ningún sitio.
///
/// Async porque un histórico de años tarda: no debe bloquear la interfaz.
/// La base de datos solo se toca al principio (comprobar el símbolo) y al
/// final (registrar), no durante la lectura/escritura.
#[tauri::command(async)]
pub fn import_ticks_mt5(
    app: AppHandle, state: State<AppState>, symbol_id: i64, path: String,
) -> Result<serde_json::Value, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).ok();
    {
        let db = state.db.lock();
        check_symbol_exists(&db, symbol_id)?;
    }
    let app_eventos = app.clone();
    let mut ultimo_aviso = std::time::Instant::now() - std::time::Duration::from_secs(1);
    let (dest, bytes, source_name, report) = write_ticks_store(
        &dir, std::path::Path::new(&path),
        &mut |bytes_read, bytes_total, ticks| {
            // como mucho 4 avisos por segundo: progreso sí, inundar no
            if ultimo_aviso.elapsed() < std::time::Duration::from_millis(250)
                && bytes_read < bytes_total { return }
            ultimo_aviso = std::time::Instant::now();
            let _ = app_eventos.emit("import-ticks-progress", ImportTicksProgress {
                bytes_read,
                bytes_total,
                ticks,
                progress: if bytes_total > 0 {
                    (bytes_read as f64 / bytes_total as f64).min(1.0)
                } else { 0.0 },
            });
        },
    )?;
    let db = state.db.lock();
    let dataset = register_ticks_dataset(&db, symbol_id, &dest, bytes, &source_name, &report)?;
    Ok(serde_json::json!({ "dataset": dataset, "calidad": report }))
}

fn check_symbol_exists(db: &Connection, symbol_id: i64) -> Result<(), String> {
    let exists: Option<i64> = db
        .query_row("select id from symbols where id = ?1", q![symbol_id], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())?;
    if exists.is_none() {
        return Err(format!("símbolo {symbol_id} no encontrado"));
    }
    Ok(())
}

/// Parsea el export MT5 en streaming escribiendo el .sqt local. Escribe a un
/// fichero parcial y solo lo renombra al destino si todo sale bien: una
/// importación fallida no deja dataset a medias ni pisa el anterior.
fn write_ticks_store(
    app_dir: &std::path::Path,
    path: &std::path::Path,
    on_progress: &mut dyn FnMut(u64, u64, u64),
) -> Result<(std::path::PathBuf, i64, String, TickImportReport), String> {
    let source = std::fs::File::open(path).map_err(|e| {
        format!("no se pudo abrir el fichero de ticks {}: {e}", path.display())
    })?;
    let source_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("ticks.csv")
        .to_string();
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("ticks")
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect::<String>();
    let dest = app_dir.join(format!("{stem}_tick.sqt"));
    let partial = app_dir.join(format!("{stem}_tick.sqt.partial"));

    let result = (|| -> Result<(i64, TickImportReport), String> {
        let out = std::fs::File::create(&partial)
            .map_err(|e| format!("no se pudo crear el fichero local de ticks: {e}"))?;
        let mut writer = TickStoreWriter::new(out)?;
        let mut write_error: Option<String> = None;
        let bytes_total = source.metadata().map(|m| m.len()).unwrap_or(0);
        let bytes_leidos = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let reader = std::io::BufReader::with_capacity(1 << 20, CountingReader {
            inner: source,
            bytes: bytes_leidos.clone(),
        });
        let mut n_ticks: u64 = 0;
        on_progress(0, bytes_total, 0);
        let report = ticks::parse_mt5_ticks(reader, &mut |tick| {
            n_ticks += 1;
            if n_ticks % 50_000 == 0 {
                on_progress(
                    bytes_leidos.load(std::sync::atomic::Ordering::Relaxed),
                    bytes_total, n_ticks);
            }
            if write_error.is_none() {
                if let Err(e) = writer.push(tick) {
                    write_error = Some(e);
                }
            }
        })?;
        on_progress(bytes_total, bytes_total, n_ticks);
        if let Some(e) = write_error {
            return Err(e);
        }
        let (_meta, bytes) = writer.finish()?;
        Ok((bytes as i64, report))
    })();

    match result {
        Ok((bytes, report)) => {
            std::fs::rename(&partial, &dest).map_err(|e| {
                let _ = std::fs::remove_file(&partial);
                format!("no se pudo guardar el fichero local de ticks: {e}")
            })?;
            Ok((dest, bytes, source_name, report))
        }
        Err(e) => {
            let _ = std::fs::remove_file(&partial);
            Err(e)
        }
    }
}

/// Registra (o actualiza) el dataset de ticks del símbolo. Hay un dataset de
/// ticks por símbolo: reimportar sustituye el anterior, como el CSV por
/// símbolo+temporalidad. `date_from`/`date_to` van en segundos, igual que en
/// los datasets de velas; el informe guardado conserva los ms exactos.
fn register_ticks_dataset(
    db: &Connection,
    symbol_id: i64,
    dest: &std::path::Path,
    bytes: i64,
    source_name: &str,
    report: &TickImportReport,
) -> Result<DataFileRow, String> {
    let calidad = serde_json::to_value(report).map_err(|e| e.to_string())?;
    db.execute(
        "insert into data_files
           (symbol_id, timeframe, storage_kind, file_path, compressed_bytes, n_bars, n_ticks,
            source_name, quality_report, date_from, date_to, status, created_at)
         values (?1, 'tick', 'mt5_ticks', ?2, ?3, 0, ?4, ?5, ?6, ?7, ?8, 'ready', ?9)
         on conflict do update set file_path = excluded.file_path,
            compressed_bytes = excluded.compressed_bytes, n_bars = 0,
            n_ticks = excluded.n_ticks, source_name = excluded.source_name,
            quality_report = excluded.quality_report,
            date_from = excluded.date_from, date_to = excluded.date_to,
            status = 'ready', created_at = excluded.created_at",
        q![
            symbol_id,
            dest.to_string_lossy(),
            bytes,
            report.ticks,
            source_name,
            calidad.to_string(),
            report.date_from_ms / 1000,
            report.date_to_ms / 1000,
            now_ts()
        ],
    )
    .map_err(|e| e.to_string())?;
    let id: i64 = db
        .query_row(
            "select id from data_files
             where symbol_id = ?1 and timeframe = 'tick' and storage_kind = 'mt5_ticks'",
            q![symbol_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    Ok(DataFileRow {
        id,
        symbol_id,
        timeframe: "tick".into(),
        storage_kind: "mt5_ticks".into(),
        compressed_bytes: bytes,
        n_bars: 0,
        n_ticks: report.ticks,
        source_name: Some(source_name.to_string()),
        date_from: Some(report.date_from_ms / 1000),
        date_to: Some(report.date_to_ms / 1000),
        status: "ready".into(),
        created_at: now_ts(),
    })
}

/// Importación completa de ticks sin Tauri, para poder testearla.
#[cfg(test)]
pub fn import_ticks_registered(
    db: &Connection,
    app_dir: &std::path::Path,
    symbol_id: i64,
    path: &std::path::Path,
) -> Result<(DataFileRow, serde_json::Value), String> {
    check_symbol_exists(db, symbol_id)?;
    let (dest, bytes, source_name, report) =
        write_ticks_store(app_dir, path, &mut |_, _, _| {})?;
    let dataset = register_ticks_dataset(db, symbol_id, &dest, bytes, &source_name, &report)?;
    let calidad = serde_json::to_value(&report).map_err(|e| e.to_string())?;
    Ok((dataset, calidad))
}

/// Prueba una estrategia sobre los ticks reales importados de su símbolo
/// (H4): señales con velas cerradas y ejecución tick a tick con bid/ask
/// reales, en streaming desde el .sqt local. La corrida queda registrada en
/// backtest_runs con mode='ticks'; el banco y la ficha siguen mostrando la
/// última corrida en barras, para no mezclar ambos resultados.
///
/// Async porque años de ticks tardan: la DB solo se toca al cargar la
/// estrategia/dataset y al registrar la corrida, no durante la lectura.
#[tauri::command(async)]
pub fn run_tick_backtest(
    state: State<AppState>, strategy_id: i64,
) -> Result<serde_json::Value, String> {
    let plan = {
        let db = state.db.lock();
        tick_backtest_plan(&db, strategy_id)?
    };
    let resultado = execute_tick_backtest(&plan)?;
    let db = state.db.lock();
    persist_tick_backtest(&db, &plan, resultado)
}

/// Todo lo que la corrida sobre ticks necesita, cargado de la DB de una vez.
struct TickBacktestPlan {
    strategy_id: i64,
    symbol_name: String,
    timeframe: String,
    rule: Rule,
    cfg: EngineCfg,
    data_file_id: i64,
    ticks_path: String,
    n_ticks_dataset: i64,
    ticks_source_name: Option<String>,
    /// Velas previas al periodo de ticks para calentar indicadores, del
    /// dataset de barras del mismo símbolo y temporalidad si existe.
    warmup_bars: Vec<Bar>,
    warmup_source_name: Option<String>,
}

fn tick_backtest_plan(db: &Connection, strategy_id: i64) -> Result<TickBacktestPlan, String> {
    let (symbol_id, symbol_name, timeframe, template_id, params_json, logic_json, direction_saved):
        (i64, String, String, Option<i64>, Option<String>, Option<String>, Option<String>) = db
        .query_row(
            "select s.symbol_id, sy.name, s.timeframe, s.template_id, s.params, s.logic, s.direction
             from strategies s join symbols sy on sy.id = s.symbol_id where s.id = ?1",
            q![strategy_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or("estrategia no encontrada")?;
    let dataset: Option<(i64, String, i64, Option<String>, Option<i64>)> = db
        .query_row(
            "select id, file_path, n_ticks, source_name, date_from from data_files
             where symbol_id = ?1 and timeframe = 'tick' and storage_kind = 'mt5_ticks'
               and status = 'ready'",
            q![symbol_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let (data_file_id, ticks_path, n_ticks_dataset, ticks_source_name, ticks_from) =
        dataset.ok_or_else(|| {
            format!(
                "no hay ticks importados para {symbol_name}: impórtalos en Datos con \
                 «Importar ticks MT5» y vuelve a probarlo"
            )
        })?;
    // Calentamiento (2026-12-30): MT5 calcula indicadores con el historial
    // anterior al periodo del Tester; sin velas previas, SophieQuant sobre
    // ticks tardaba semanas en poder operar y la paridad no cuadraba. Se
    // usan las últimas 1000 velas del dataset de barras del mismo símbolo
    // y temporalidad que terminan antes de que empiecen los ticks, solo
    // para indicadores, sin operar en ese tramo.
    let (warmup_bars, warmup_source_name) = {
        let fila: Option<(String, Option<String>)> = db
            .query_row(
                "select file_path, source_name from data_files
                 where symbol_id = ?1 and timeframe = ?2 and status = 'ready'
                   and storage_kind != 'mt5_ticks'
                 order by n_bars desc limit 1",
                q![symbol_id, timeframe],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        match (fila, ticks_from) {
            (Some((path, source)), Some(desde)) => {
                let tf_secs = crate::engine::datastore::tf_minutes(&timeframe)
                    .map(|m| m as i64 * 60).unwrap_or(0);
                let mut previas: Vec<Bar> = Qfn::read(std::path::Path::new(&path))
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|b| b.time + tf_secs <= desde)
                    .collect();
                if previas.len() > 1000 {
                    previas.drain(..previas.len() - 1000);
                }
                if previas.is_empty() { (previas, None) } else { (previas, source) }
            }
            _ => (Vec::new(), None),
        }
    };
    let cfg = cfg_for_symbol(db, strategy_id);
    let rule = Rule::from_saved(
        logic_json.as_deref(), params_json.as_deref(), template_id,
        Direction::from_saved(direction_saved.as_deref()), Some(&cfg),
    )?;
    Ok(TickBacktestPlan {
        strategy_id,
        symbol_name,
        timeframe,
        rule,
        cfg,
        data_file_id,
        ticks_path,
        n_ticks_dataset,
        ticks_source_name,
        warmup_bars,
        warmup_source_name,
    })
}

fn execute_tick_backtest(
    plan: &TickBacktestPlan,
) -> Result<tick_backtest::TickBacktestOutput, String> {
    let mut engine = TickBacktester::new_rule(&plan.timeframe, &plan.rule, &plan.cfg)?
    .collect_bars(true);
    engine.warm_up(&plan.warmup_bars);
    ticks::read_tick_store_file(std::path::Path::new(&plan.ticks_path), &mut |tick| {
        engine.push_tick(tick);
    })?;
    Ok(engine.finish())
}

fn persist_tick_backtest(
    db: &Connection,
    plan: &TickBacktestPlan,
    resultado: tick_backtest::TickBacktestOutput,
) -> Result<serde_json::Value, String> {
    let comparacion = tick_backtest::compare_with_bars_rule_warmup(
        &resultado, &plan.rule, &plan.cfg, &plan.warmup_bars);
    let m = &resultado.output.metrics;
    db.execute(
        "insert into backtest_runs (strategy_id, data_file_id, engine_cfg,
           net_profit, gross_profit, profit_factor, win_rate, max_dd, rdd, sharpe,
           sortino, z_score, r_squared, n_trades, avg_trade, wfe, total_costs,
           equity, oos_frac, mode, status)
         values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                 ?15, 0, ?16, ?17, null, 'ticks', 'done')",
        q![
            plan.strategy_id,
            plan.data_file_id,
            serde_json::to_string(&plan.cfg).unwrap_or_default(),
            m.net_profit, m.gross_profit, m.profit_factor, m.win_rate, m.max_dd,
            m.rdd, m.sharpe, m.sortino, m.z_score, m.r_squared,
            m.n_trades as i64, m.avg_trade, m.total_costs,
            serde_json::to_string(&resultado.output.equity).unwrap_or_default(),
        ],
    )
    .map_err(|e| e.to_string())?;
    let run_id = db.last_insert_rowid();
    // las operaciones se devuelven acotadas: con años de ticks pueden ser
    // miles y la interfaz solo necesita enseñar el resumen y una muestra
    const MAX_TRADES: usize = 500;
    let total_trades = resultado.output.trades.len();
    let trades: Vec<_> = resultado.output.trades.iter().take(MAX_TRADES).collect();
    // R1.2: desglose agregado de toda la corrida (no solo de la muestra
    // acotada de operaciones); null si alguna operación no trae desglose
    let costes = if resultado.output.trades.iter().all(|t| t.costs.is_some()) {
        let mut suma = crate::engine::types::TradeCosts::default();
        for t in &resultado.output.trades {
            let c = t.costs.unwrap();
            suma.gross_profit += c.gross_profit;
            suma.spread += c.spread;
            suma.slippage += c.slippage;
            suma.commission += c.commission;
            suma.swap += c.swap;
        }
        serde_json::json!({
            "grossProfit": suma.gross_profit,
            "spread": suma.spread,
            "slippage": suma.slippage,
            "commission": suma.commission,
            "swap": suma.swap,
            "total": suma.total(),
        })
    } else {
        serde_json::Value::Null
    };
    Ok(serde_json::json!({
        "runId": run_id,
        "mode": "ticks",
        "symbol": plan.symbol_name,
        "timeframe": plan.timeframe,
        "direction": plan.rule.direction.as_str(),
        "dataFileId": plan.data_file_id,
        "nTicks": resultado.n_ticks,
        "nTicksDataset": plan.n_ticks_dataset,
        "sourceName": plan.ticks_source_name,
        "nBars": resultado.n_bars,
        "dateFromMs": resultado.date_from_ms,
        "dateToMs": resultado.date_to_ms,
        "metrics": m,
        "equity": resultado.output.equity,
        "trades": trades,
        "tradesTruncadas": total_trades > MAX_TRADES,
        "costes": costes,
        "posicionAbierta": resultado.posicion_abierta,
        "calentamiento": {
            "velas": resultado.warmup_bars,
            "desdeMs": resultado.warmup_from_ms,
            "hastaMs": resultado.warmup_to_ms,
            "fuente": plan.warmup_source_name,
            "aviso": if resultado.warmup_bars > 0 {
                format!(
                    "Indicadores calentados con {} velas anteriores al periodo de ticks{}, como hace MT5 con su historial; en ese tramo no se opera.",
                    resultado.warmup_bars,
                    plan.warmup_source_name.as_ref()
                        .map(|f| format!(" (de {f})")).unwrap_or_default())
            } else {
                "Sin velas anteriores para calentar indicadores: las primeras velas del periodo pueden no operar hasta que los indicadores tengan historial, mientras MT5 sí usa el suyo. Importa barras del mismo símbolo y temporalidad anteriores a los ticks para comparar en igualdad.".to_string()
            },
        },
        "comparacion": comparacion,
    }))
}

/// Corrida sobre ticks completa sin Tauri, para poder testearla.
#[cfg(test)]
pub fn run_tick_backtest_registered(
    db: &Connection,
    strategy_id: i64,
) -> Result<serde_json::Value, String> {
    let plan = tick_backtest_plan(db, strategy_id)?;
    let resultado = execute_tick_backtest(&plan)?;
    persist_tick_backtest(db, &plan, resultado)
}

#[tauri::command]
pub fn list_templates(state: State<AppState>) -> Result<Vec<TemplateRow>, String> {
    let db = state.db.lock();
    seed_templates(&db).map_err(|e| e.to_string())?;
    let mut st = db.prepare("select id, name, source from strategy_templates order by id").map_err(|e| e.to_string())?;
    let rows = st.query_map([], |r| Ok(TemplateRow { id: r.get(0)?, name: r.get(1)?, source: r.get(2)? }))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    Ok(rows)
}

// ── builds ──────────────────────────────────────────────────────────

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct BuildEvent {
    build_id: i64,
    level: &'static str,
    message: String,
    passed: u32,
    total: u32,
    progress: f64,
}

struct TauriReporter {
    app: AppHandle,
    build_id: i64,
    db_path: String,
}
impl BuildReporter for TauriReporter {
    fn report(&self, level: &str, msg: &str, passed: u32, total: u32, progress: f64) {
        let progress_db = open_thread_db(&self.db_path)
            .and_then(|db| persist_build_progress(&db, self.build_id, passed, total));
        if let Err(e) = progress_db {
            let _ = self.app.emit("build-event", BuildEvent {
                build_id: self.build_id,
                level: "error",
                message: format!("no se pudo guardar el progreso del build: {e}"),
                passed,
                total,
                progress,
            });
        }
        let l = match level { "err" => "error", "warn" => "warn", _ => "info" };
        let _ = self.app.emit("build-event", BuildEvent {
            build_id: self.build_id, level: l,
            message: msg.to_string(), passed, total, progress,
        });
    }
    fn cancelled(&self) -> bool { CANCEL_BUILD.load(Ordering::Relaxed) }
    fn paused(&self) -> bool { PAUSE_BUILD.load(Ordering::Relaxed) }
}

#[tauri::command]
pub fn start_build(app: AppHandle, state: State<AppState>, config: BuildConfig) -> Result<i64, String> {
    // el dataset debe existir para el símbolo/TF
    let (dataset_path, data_file_id) = {
        let db = state.db.lock();
        let row: Option<(String, i64)> = db
            .query_row(
                "select file_path, id from data_files where symbol_id = ?1 and timeframe = ?2 and status = 'ready'
                 order by n_bars desc limit 1",
                q![config.symbol_id, config.timeframe],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional().map_err(|e| e.to_string())?;
        row.ok_or_else(|| "no hay datos para este símbolo/TF — importa un CSV en Datos".to_string())?
    };

    let bars: Vec<Bar> = Qfn::read(std::path::Path::new(&dataset_path)).map_err(|e| e.to_string())?;
    if bars.len() < 200 {
        return Err(format!("dataset demasiado pequeño ({} barras); importa al menos 200", bars.len()));
    }

    // validar los filtros antes de generar: una metrica o un operador que no
    // existen no pueden fallar en silencio durante la busqueda
    for f in &config.filters {
        if !crate::engine::robust::metric_exists(&f.metric) {
            return Err(format!(
                "metrica desconocida: '{}'. Disponibles: {}",
                f.metric,
                crate::engine::robust::METRICAS
                    .iter()
                    .map(|(k, _, _)| *k)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if !matches!(f.op.as_str(), ">=" | "<=" | ">" | "<") {
            return Err(format!("operador desconocido: '{}' (usa >=, <=, > o <)", f.op));
        }
    }

    CANCEL_BUILD.store(false, Ordering::Relaxed);

    // la build se mide con los parametros REALES del simbolo (pip, contrato,
    // spread por sesion, swaps): antes se usaba el de por defecto para todos
    let engine_cfg = {
        let db = state.db.lock();
        cfg_for_symbol_id(&db, config.symbol_id)
    };

    let db = state.db.lock();
    db.execute(
        "insert into builds (kind, config, status, n_total, started_at) values ('builder', ?1, 'running', ?2, ?3)",
        q![serde_json::to_string(&config).unwrap_or_default(), config.n_target, now_ts()],
    ).map_err(|e| e.to_string())?;
    let build_id = db.last_insert_rowid();
    drop(db);

    let db_path = state.db_path.clone();

    let app2 = app.clone();
    let total = config.n_target;
    std::thread::spawn(move || {
        let reporter = TauriReporter { app: app2.clone(), build_id, db_path: db_path.clone() };
        let conn = match open_thread_db(&db_path) {
            Ok(c) => c,
            Err(e) => {
                let message = format!("No se pudo iniciar el motor del build: {e}");
                if let Ok(db) = Connection::open(&db_path) {
                    if let Err(update_error) = finish_build(&db, build_id, "error", 0, total, &message) {
                        reporter.report(
                            "err",
                            &format!("{message}; tampoco se pudo persistir el error: {update_error}"),
                            0,
                            total,
                            1.0,
                        );
                        return;
                    }
                }
                reporter.report("err", &message, 0, total, 1.0);
                return;
            }
        };

        let outcome = genetic::build(&bars, &engine_cfg, &config, &reporter);

        // persistir estrategias pasadas
        let ins_strategy = |th: &Connection, s: &genetic::GenStrat|
            -> Result<(i64, serde_json::Value, String), rusqlite::Error> {
            let core = ops::StrategyCore::from_rule(
                0, s.name.clone(), s.rule.clone(), bars.clone());
            let fingerprint = crate::engine::verdicts::fingerprint(
                &core, &engine_cfg, Some(data_file_id));
            let detail = serde_json::json!({
                "wfe": s.robust.wfe,
                "mcSurvival": s.robust.mc_survival,
                "spp": s.robust.spp,
                "perfil": s.robust.perfil,
                "score": s.robust.score,
                "avanzado": s.robust.avanzado,
                "calificado": s.robust.calificado,
                "datasetId": data_file_id,
                "methodVersion": crate::engine::verdicts::ROBUSTNESS_VERSION,
                "candidatosEvaluados": outcome.candidatos_evaluados,
                "pasaronFiltros": outcome.pasaron_filtros,
                "diagnostico": outcome.diagnostico,
                "fingerprint": fingerprint,
                // Procedencia durable (2026-12-30): con robustez estricta
                // la búsqueda solo leyó el entrenamiento y validación y
                // holdout no se usaron para buscar. Sin esto constando,
                // walk-forward y holdout perdían su evidencia al leer el
                // veredicto guardado.
                "procedencia": {
                    "busquedaSoloEntrenamiento": config.por_robustez,
                    "validacionYHoldoutNoUsadosParaBuscar": config.por_robustez,
                    "datasetId": data_file_id,
                    "methodVersion": crate::engine::verdicts::ROBUSTNESS_VERSION,
                    "fingerprint": fingerprint,
                    "origen": if config.por_robustez {
                        "generacion_estricta"
                    } else {
                        "generacion_sin_robustez_estricta"
                    },
                },
            });
            th.execute(
                "insert into strategies (name, symbol_id, timeframe, template_id, origin, logic, params,
                   direction, status, robust_score, robust_detail)
                 values (?1, ?2, ?3, ?4, 'builder', ?5, ?6, ?9, 'active', ?7, ?8)",
                q![s.name, config.symbol_id, config.timeframe, config.template_id,
                   s.rule.to_json().to_string(),
                   serde_json::json!({
                       "p": s.rule.as_template().map(|(_, p)| p).unwrap_or([0.0, 0.0, 0.0]),
                       "direction": s.rule.direction.as_str(),
                       "rule": s.rule,
                   }).to_string(),
                   s.robust.score,
                   detail.to_string(),
                   s.rule.direction.as_str()],
            )?;
            Ok((th.last_insert_rowid(), detail, fingerprint))
        };

        let mut passed_n = 0u32;
        for s in &outcome.strategies {
            if reporter.cancelled() { break }
            match ins_strategy(&conn, s).and_then(|(sid, detail, fingerprint)| {
                conn.execute(
                    "insert into backtest_runs (strategy_id, data_file_id, engine_cfg, build_id,
                       net_profit, gross_profit, profit_factor, win_rate, max_dd, rdd, sharpe,
                       sortino, z_score, r_squared, n_trades, avg_trade, wfe, total_costs,
                       equity, oos_frac, status)
                     values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, 0, ?17, ?18, ?19, 'done')",
                    q![sid, data_file_id,
                       serde_json::to_string(&engine_cfg).unwrap_or_default(), build_id,
                       s.result.metrics.net_profit, s.result.metrics.gross_profit,
                       s.result.metrics.profit_factor, s.result.metrics.win_rate,
                       s.result.metrics.max_dd, s.result.metrics.rdd, s.result.metrics.sharpe,
                       s.result.metrics.sortino, s.result.metrics.z_score, s.result.metrics.r_squared,
                       s.result.metrics.n_trades as i64, s.result.metrics.avg_trade,
                       s.result.metrics.total_costs,
                       serde_json::to_string(&s.result.equity).unwrap_or_default(),
                       ops::oos_frac_of(&bars, &s.result.trades)],
                ).map(|_| (sid, detail, fingerprint))
            }).and_then(|(sid, detail, fingerprint)| {
                // La calificada con robustez estricta deja también sus filas
                // de veredicto: sin esto el Banco la enseñaba «SIN
                // EVIDENCIA» pese a haber pasado las puertas (2026-12-30).
                if s.robust.calificado {
                    let core = ops::StrategyCore::from_rule(
                        sid, s.name.clone(), s.rule.clone(), bars.clone());
                    let holdout = crate::engine::verdicts::holdout_check(&core, &engine_cfg);
                    let checks = crate::engine::verdicts::from_qualified_detail(&detail, holdout);
                    persist_verdict_rows(&conn, sid, &checks, Some(&fingerprint), now_ts())
                        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
                }
                Ok(sid)
            }) {
                Ok(_) => {
                    passed_n += 1;
                    // el log dice por que se ha quedado: score de robustez y por que
                    let _ = reporter.report(
                        "info",
                        &format!(
                            "PASSED #{}: {} · PF {} · DD {} % · robustez {}",
                            passed_n,
                            s.name,
                            round2f(s.result.metrics.profit_factor),
                            round2f(s.result.metrics.max_dd),
                            round2f(s.robust.score),
                        ),
                        passed_n,
                        total,
                        1.0,
                    );
                }
                Err(e) => { let _ = reporter.report("err", &format!("db error: {e}"), passed_n, total, 1.0); }
            }
        }
        let final_status = if reporter.cancelled() { "cancelled" } else { "done" };
        let final_message = format!(
            "{}\nGuardadas: {passed_n} de {} estrategias.",
            outcome.summary, config.n_target
        );
        if let Err(e) = finish_build(&conn, build_id, final_status, passed_n, total, &final_message) {
            reporter.report("err", &format!("no se pudo guardar el resultado final del build: {e}"), passed_n, total, 1.0);
        }
        reporter.report("info", &final_message, passed_n, total, 1.0);
    });

    Ok(build_id)
}

fn open_thread_db(path: &str) -> rusqlite::Result<Connection> {
    let c = datastore::open(std::path::Path::new(path))?;
    datastore::init_schema(&c)?;
    Ok(c)
}

fn persist_build_progress(
    db: &Connection,
    build_id: i64,
    passed: u32,
    total: u32,
) -> rusqlite::Result<()> {
    db.execute(
        "update builds set n_passed = ?1, n_total = ?2 where id = ?3",
        q![passed, total, build_id],
    )?;
    Ok(())
}

fn finish_build(
    db: &Connection,
    build_id: i64,
    status: &str,
    passed: u32,
    total: u32,
    summary: &str,
) -> rusqlite::Result<()> {
    db.execute(
        "update builds set status = ?1, n_passed = ?2, n_total = ?3, finished_at = ?4, result_summary = ?5 where id = ?6",
        q![status, passed, total, now_ts(), summary, build_id],
    )?;
    Ok(())
}

#[tauri::command]
pub fn list_builds(state: State<AppState>) -> Result<Vec<serde_json::Value>, String> {
    let db = state.db.lock();
    let mut st = db.prepare(
        "select id, kind, status, n_passed, n_total, started_at, finished_at, result_summary from builds order by id desc").map_err(|e| e.to_string())?;
    let rows = st.query_map([], |r| {
        Ok(serde_json::json!({
            "id": r.get::<_, i64>(0)?, "kind": r.get::<_, String>(1)?,
            "status": r.get::<_, String>(2)?, "nPassed": r.get::<_, i64>(3)?,
            "nTotal": r.get::<_, i64>(4)?, "startedAt": r.get::<_, Option<i64>>(5)?,
            "finishedAt": r.get::<_, Option<i64>>(6)?,
            "resultSummary": r.get::<_, Option<String>>(7)?,
        }))
    }).map_err(|e| e.to_string())?
    .collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    Ok(rows)
}

#[tauri::command]
pub fn cancel_build() -> Result<(), String> {
    CANCEL_BUILD.store(true, Ordering::Relaxed);
    Ok(())
}

// ── bank ────────────────────────────────────────────────────────────

#[tauri::command]
pub fn list_bank(state: State<AppState>) -> Result<Vec<serde_json::Value>, String> {
    let db = state.db.lock();
    list_bank_rows(&db)
}

/// Elimina una estrategia del Banco con todo lo que depende de ella:
/// corridas, veredictos, historial de análisis, análisis personalizados,
/// exportaciones registradas y corridas de cartera que la incluían. No se
/// tocan los datos importados ni ningún .mq5 ya guardado fuera de la app.
#[tauri::command]
pub fn delete_strategy(
    state: State<AppState>, strategy_id: i64,
) -> Result<serde_json::Value, String> {
    let db = state.db.lock();
    delete_strategy_registered(&db, strategy_id)
}

/// Elimina varias estrategias del Banco de una vez, en una sola
/// transacción: o se borran todas las seleccionadas o no se borra ninguna.
#[tauri::command]
pub fn delete_strategies(
    state: State<AppState>, strategy_ids: Vec<i64>,
) -> Result<serde_json::Value, String> {
    let db = state.db.lock();
    delete_strategies_registered(&db, &strategy_ids)
}

/// Borrado sin Tauri, para poder testearlo. Explícito tabla a tabla en una
/// transacción: no se depende de que el pragma foreign_keys esté activo en
/// esta conexión, y si algo falla no se borra nada a medias.
fn delete_strategy_inner(
    db: &Connection, strategy_id: i64,
) -> Result<serde_json::Value, String> {
    let nombre: Option<String> = db
        .query_row(
            "select name from strategies where id = ?1",
            q![strategy_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let nombre = nombre.ok_or_else(|| {
        "esa estrategia ya no existe en el Banco; puede que ya se hubiera eliminado.".to_string()
    })?;

    let borrar = |db: &Connection| -> Result<serde_json::Value, String> {
        // (cuerpo compartido por el borrado individual y el múltiple)
        let mut conteos = serde_json::Map::new();
        // custom_analyses se crea bajo demanda; si aún no existe, nada que borrar.
        let existe_custom: bool = db
            .query_row(
                "select count(*) from sqlite_master where type = 'table' and name = 'custom_analyses'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map_err(|e| e.to_string())? > 0;
        let tablas: &[(&str, &str)] = &[
            ("corridas", "delete from backtest_runs where strategy_id = ?1"),
            ("veredictos", "delete from strategy_verdicts where strategy_id = ?1"),
            ("historial", "delete from analysis_runs where strategy_id = ?1"),
            ("exportaciones", "delete from exports where strategy_id = ?1"),
        ];
        for (clave, sql) in tablas {
            let n = db.execute(sql, q![strategy_id]).map_err(|e| e.to_string())?;
            conteos.insert((*clave).into(), serde_json::json!(n));
        }
        if existe_custom {
            let n = db
                .execute("delete from custom_analyses where strategy_id = ?1", q![strategy_id])
                .map_err(|e| e.to_string())?;
            conteos.insert("analisisPersonalizados".into(), serde_json::json!(n));
        }
        // Registro demo de esta estrategia (magic = 910000000 + id): si la
        // estrategia desaparece del Banco, su seguimiento demo también.
        let existe_demo: bool = db
            .query_row(
                "select count(*) from sqlite_master where type = 'table' and name = 'demo_events'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map_err(|e| e.to_string())? > 0;
        if existe_demo {
            let n = db
                .execute(
                    "delete from demo_events where magic = ?1",
                    q![910_000_000 + strategy_id],
                )
                .map_err(|e| e.to_string())?;
            conteos.insert("registroDemo".into(), serde_json::json!(n));
        }
        // Corridas de cartera guardadas que incluían esta estrategia: sin
        // ella sus pesos y métricas ya no describen ninguna cartera real.
        let mut st = db
            .prepare("select id, strategy_ids from portfolio_runs")
            .map_err(|e| e.to_string())?;
        let carteras: Vec<(i64, String)> = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        drop(st);
        let mut carteras_borradas = 0usize;
        for (id, ids_json) in carteras {
            let contiene = serde_json::from_str::<Vec<i64>>(&ids_json)
                .map(|ids| ids.contains(&strategy_id))
                .unwrap_or(false);
            if contiene {
                carteras_borradas += db
                    .execute("delete from portfolio_runs where id = ?1", q![id])
                    .map_err(|e| e.to_string())?;
            }
        }
        conteos.insert("carteras".into(), serde_json::json!(carteras_borradas));
        let n = db
            .execute("delete from strategies where id = ?1", q![strategy_id])
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("esa estrategia ya no existe en el Banco.".into());
        }
        Ok(serde_json::json!({
            "id": strategy_id,
            "nombre": nombre,
            "borrado": conteos,
        }))
    };

    borrar(db)
}

pub fn delete_strategy_registered(
    db: &Connection, strategy_id: i64,
) -> Result<serde_json::Value, String> {
    db.execute_batch("begin immediate").map_err(|e| e.to_string())?;
    match delete_strategy_inner(db, strategy_id) {
        Ok(resultado) => {
            db.execute_batch("commit").map_err(|e| e.to_string())?;
            Ok(resultado)
        }
        Err(e) => {
            let _ = db.execute_batch("rollback");
            Err(format!("no se ha podido eliminar la estrategia: {e}"))
        }
    }
}

/// Borrado múltiple sin Tauri, para poder testearlo. Una sola transacción
/// para toda la selección: si alguna ya no existe, no se borra ninguna y
/// el error lo dice, para no dejar el Banco a medias sin que se note.
pub fn delete_strategies_registered(
    db: &Connection, strategy_ids: &[i64],
) -> Result<serde_json::Value, String> {
    let mut ids: Vec<i64> = Vec::new();
    for id in strategy_ids {
        if !ids.contains(id) { ids.push(*id); }
    }
    if ids.is_empty() {
        return Err("no hay ninguna estrategia seleccionada para eliminar.".into());
    }
    db.execute_batch("begin immediate").map_err(|e| e.to_string())?;
    let resultado = (|| -> Result<Vec<serde_json::Value>, String> {
        let mut borradas = Vec::new();
        for id in &ids {
            borradas.push(delete_strategy_inner(db, *id)?);
        }
        Ok(borradas)
    })();
    match resultado {
        Ok(borradas) => {
            db.execute_batch("commit").map_err(|e| e.to_string())?;
            Ok(serde_json::json!({
                "eliminadas": borradas.len(),
                "estrategias": borradas,
            }))
        }
        Err(e) => {
            let _ = db.execute_batch("rollback");
            Err(format!(
                "no se ha eliminado ninguna estrategia de la selección: {e}"))
        }
    }
}

/// Importa el registro demo que el EA escribe solo en
/// MQL5/Files/SophieQuant/demo_<magic>.csv. Reimportar el mismo fichero
/// cada semana solo añade lo nuevo; no se guarda ningún dato de cuenta.
#[tauri::command]
pub fn import_demo_log(
    state: State<AppState>, path: String,
) -> Result<serde_json::Value, String> {
    let texto = std::fs::read_to_string(&path).map_err(|e| {
        format!("no se ha podido leer el registro demo elegido: {e}")
    })?;
    let (eventos, descartadas) = crate::engine::demo::parse_demo_log(&texto)?;
    let db = state.db.lock();
    let (nuevos, repetidos) = crate::engine::demo::import_demo_events(&db, &eventos)?;
    Ok(serde_json::json!({
        "nuevos": nuevos,
        "repetidos": repetidos,
        "descartadas": descartadas,
        "resumen": crate::engine::demo::demo_summary(&db)?,
    }))
}

#[tauri::command]
pub fn list_demo_summary(
    state: State<AppState>,
) -> Result<Vec<serde_json::Value>, String> {
    let db = state.db.lock();
    crate::engine::demo::demo_summary(&db)
}

fn list_bank_rows(db: &Connection) -> Result<Vec<serde_json::Value>, String> {
    let mut st = db.prepare(
        "select s.id, s.name, sy.name, s.timeframe, s.status,
                b.net_profit, b.profit_factor, b.win_rate, b.max_dd, b.n_trades, b.sharpe, b.oos_frac,
                s.robust_score, s.robust_detail, b.data_file_id, s.direction, s.created_at
         from strategies s
         join symbols sy on sy.id = s.symbol_id
         left join backtest_runs b on b.strategy_id = s.id and b.id = (
            select id from backtest_runs where strategy_id = s.id and mode = 'bars' order by id desc limit 1)
         order by (b.net_profit is null), b.net_profit desc").map_err(|e| e.to_string())?;
    let rows = st.query_map([], |r| {
        // Sin la curva de equity: el Banco no la pinta y traerla por cada
        // estrategia (miles de puntos en JSON) era el tirón al entrar en la
        // pantalla (2026-12-28). La ficha la pide en get_strategy.
        let robust_detail: Option<String> = r.get(13)?;
        let run_dataset_id: Option<i64> = r.get(14)?;
        let robust_qualified = robust_detail
            .and_then(|detail| serde_json::from_str::<serde_json::Value>(&detail).ok())
            .map(|detail| {
                detail["calificado"].as_bool() == Some(true)
                    && detail["methodVersion"].as_i64() == Some(crate::engine::verdicts::ROBUSTNESS_VERSION)
                    && run_dataset_id.is_some()
                    && detail["datasetId"].as_i64() == run_dataset_id
            })
            .unwrap_or(false);
        Ok(serde_json::json!({
            "id": r.get::<_, i64>(0)?,
            "name": r.get::<_, String>(1)?,
            "symbol": r.get::<_, String>(2)?,
            "timeframe": r.get::<_, String>(3)?,
            "status": r.get::<_, String>(4)?,
            "direction": Direction::from_saved(r.get::<_, Option<String>>(15)?.as_deref()).as_str(),
            "createdAt": r.get::<_, Option<i64>>(16)?,
            "netProfit": r.get::<_, Option<f64>>(5)?,
            "profitFactor": r.get::<_, Option<f64>>(6)?,
            "winRate": r.get::<_, Option<f64>>(7)?,
            "maxDD": r.get::<_, Option<f64>>(8)?,
            "nTrades": r.get::<_, Option<i64>>(9)?,
            "sharpe": r.get::<_, Option<f64>>(10)?,
            "robustScore": if robust_qualified { r.get::<_, Option<f64>>(12)? } else { None },
            "lastRun": {
                "equity": serde_json::Value::Null,
                "oosFrac": r.get::<_, Option<f64>>(11)?,
                "status": "done",
            },
        }))
    }).map_err(|e| e.to_string())?
    .collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    Ok(rows)
}

#[tauri::command]
pub fn get_strategy(state: State<AppState>, id: i64) -> Result<Option<serde_json::Value>, String> {
    let db = state.db.lock();
    let mut st = db.prepare(
        "select s.id, s.name, sy.name, s.timeframe, s.status, s.template_id,
                b.net_profit, b.profit_factor, b.win_rate, b.max_dd, b.sharpe, b.n_trades,
                b.r_squared, b.z_score, b.avg_trade, b.rdd, b.equity, b.oos_frac,
                s.params, s.logic, s.direction, b.total_costs, s.created_at,
                df.id, df.timeframe, df.storage_kind, df.source_name, df.date_from, df.date_to, df.n_bars
         from strategies s
         join symbols sy on sy.id = s.symbol_id
         left join backtest_runs b on b.strategy_id = s.id
         left join data_files df on df.id = b.data_file_id
             and b.id = (select id from backtest_runs where strategy_id = s.id and mode = 'bars' order by id desc limit 1)
         where s.id = ?1").map_err(|e| e.to_string())?;
    let row = st.query_row(q![id], |r| {
        let equity_raw: Option<String> = r.get(16).ok();
        let params_raw: Option<String> = r.get(18)?;
        let logic_raw: Option<String> = r.get(19)?;
        let direction = Direction::from_saved(r.get::<_, Option<String>>(20)?.as_deref());
        let rule = rule_json(logic_raw.as_deref(), params_raw.as_deref(),
            r.get::<_, Option<i64>>(5)?, direction);
        Ok(serde_json::json!({
            "id": r.get::<_, i64>(0)?,
            "name": r.get::<_, String>(1)?,
            "symbol": r.get::<_, String>(2)?,
            "timeframe": r.get::<_, String>(3)?,
            "status": r.get::<_, String>(4)?,
            "templateId": r.get::<_, Option<i64>>(5)?,
            "direction": direction.as_str(),
            "rule": rule,
            "params": params_raw.as_deref().and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok()).unwrap_or(serde_json::Value::Null),
            "logic": logic_raw.as_deref().and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok()).unwrap_or(serde_json::Value::Null),
            "metrics": {
                "netProfit": r.get::<_, Option<f64>>(6)?,
                "profitFactor": r.get::<_, Option<f64>>(7)?,
                "winRate": r.get::<_, Option<f64>>(8)?,
                "maxDD": r.get::<_, Option<f64>>(9)?,
                "sharpe": r.get::<_, Option<f64>>(10)?,
                "nTrades": r.get::<_, Option<i64>>(11)?,
                "rSquared": r.get::<_, Option<f64>>(12)?,
                "zScore": r.get::<_, Option<f64>>(13)?,
                "avgTrade": r.get::<_, Option<f64>>(14)?,
                "rdd": r.get::<_, Option<f64>>(15)?,
                "totalCosts": r.get::<_, Option<f64>>(21)?,
            },
            "createdAt": r.get::<_, Option<i64>>(22)?,
            "lastRun": {
                "equity": equity_raw.and_then(|e| serde_json::from_str::<Vec<f64>>(&e).ok()),
                "status": "done",
                // De qué datos salen las métricas de la ficha: sin esta
                // etiqueta se confundían con la comparación sobre ticks,
                // que prueba otro periodo (2026-12-28).
                "dataset": {
                    "id": r.get::<_, Option<i64>>(23)?,
                    "timeframe": r.get::<_, Option<String>>(24)?,
                    "storageKind": r.get::<_, Option<String>>(25)?,
                    "sourceName": r.get::<_, Option<String>>(26)?,
                    "dateFrom": r.get::<_, Option<i64>>(27)?,
                    "dateTo": r.get::<_, Option<i64>>(28)?,
                    "nBars": r.get::<_, Option<i64>>(29)?,
                },
            },
        }))
    }).optional().map_err(|e| e.to_string())?;
    Ok(row)
}

// ── export ──────────────────────────────────────────────────────────

#[tauri::command]
pub fn export_strategy(
    state: State<AppState>,
    strategy_id: i64,
    platform: String,
) -> Result<serde_json::Value, String> {
    let plat = Platform::from_str(&platform).ok_or("plataforma no soportada: solo se exporta a MetaTrader 5 (MQL5)")?;
    let db = state.db.lock();
    let (name, template_id, params_json, logic_json, direction_saved, symbol, timeframe):
        (String, Option<i64>, Option<String>, Option<String>, Option<String>, String, String) = db
        .query_row(
            "select s.name, s.template_id, s.params, s.logic, s.direction, sym.name, s.timeframe \
             from strategies s join symbols sym on sym.id = s.symbol_id where s.id = ?1",
            q![strategy_id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
            }).optional().map_err(|e| e.to_string())?
        .ok_or("estrategia no encontrada")?;
    let direction = Direction::from_saved(direction_saved.as_deref());
    // la configuracion real con la que se corrio el backtest: los supuestos del
    // export tienen que ser los de verdad, no unos genericos
    let cfg_raw: Option<String> = db
        .query_row(
            "select engine_cfg from backtest_runs where strategy_id = ?1 and mode = 'bars' order by id desc limit 1",
            q![strategy_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let cfg: EngineCfg = cfg_raw
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    // la regla común manda; una antigua de plantilla hereda la salida de
    // la configuración con la que se corrió su backtest
    let rule = Rule::from_saved(
        logic_json.as_deref(), params_json.as_deref(), template_id, direction, Some(&cfg),
    )?;
    // identidad del EA: magic estable por estrategia y guarda de
    // símbolo/timeframe, para que no opere donde no debe ni gestione
    // posiciones ajenas
    let ctx = export::ExportContext {
        strategy_id: Some(strategy_id),
        symbol,
        timeframe,
    };
    let code = export::strategy_code_rule(plat, &name, &rule, &cfg, &ctx)?;
    let verificacion = export::verification_rule(&name, &rule, &cfg, &ctx);

    drop(db);
    let db2 = state.db.lock();
    db2.execute(
        "insert into exports (strategy_id, platform, file_name) values (?1, ?2, ?3)",
        q![strategy_id, plat.as_str(), format!("{name}.{}", plat.extension())],
    ).map_err(|e| e.to_string())?;
    drop(db2);
    Ok(serde_json::json!({ "code": code, "verificacion": verificacion }))
}

// ── settings mínimos ─────────────────────────────────────────────────

// ── Custom Analysis: enlace con scripts de Python ──────────────────

/// Ejecuta un script de Python sobre los datos de una estrategia.
///
/// El script lo elige el usuario. Se invoca SIN shell (no se concatenan
/// comandos) y con un tiempo limite; si se cuelga, se le mata. La salida se
/// valida antes de trustarla (solo campos conocidos).
#[tauri::command(async)]
pub fn run_custom_analysis(
    app: AppHandle,
    state: State<AppState>,
    strategy_id: i64,
    script_path: String,
) -> Result<serde_json::Value, String> {
    let script = std::path::Path::new(&script_path);
    if !script.exists() {
        return Err(format!("no encuentro el script '{}'", script_path));
    }
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let work = dir.join("custom_analysis");
    std::fs::create_dir_all(&work).ok();

    // ── entrada: estrategia + CSV con las barras ───────────────────
    let (core, bars_path) = {
        let db = state.db.lock();
        let core = load_core(&db, strategy_id)?;
        let path: String = db
            .query_row(
                "select df.file_path from backtest_runs b
                 join data_files df on df.id = b.data_file_id
                 where b.strategy_id = ?1 and b.mode = 'bars' order by b.id desc limit 1",
                q![strategy_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .unwrap_or_default();
        (core, path)
    };
    // el CSV de barras lo lee el script: se exporta desde el QFN
    let csv_path = work.join(format!("strategy_{}_bars.csv", strategy_id));
    if !bars_path.is_empty() {
        if let Ok(bars) = datastore::Qfn::read(std::path::Path::new(&bars_path)) {
            let mut s = String::from("time,open,high,low,close,volume\n");
            for b in &bars {
                s.push_str(&format!(
                    "{},{},{},{},{},{}\n",
                    b.time, b.open, b.high, b.low, b.close, b.volume
                ));
            }
            std::fs::write(&csv_path, s).map_err(|e| e.to_string())?;
        }
    }
    let input_path = work.join(format!("strategy_{}_input.json", strategy_id));
    let output_path = work.join(format!("strategy_{}_output.json", strategy_id));
    let contrato = crate::engine::analysis::contract(&core, &csv_path, 0);
    std::fs::write(&input_path, contrato.to_string()).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&output_path);

    // ── ejecucion: python <script> --input <json> --output <json> ──
    let mut cmd = std::process::Command::new("python");
    cmd.arg(script)
        .arg("--input")
        .arg(&input_path)
        .arg("--output")
        .arg(&output_path)
        .current_dir(&work)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().map_err(|e| format!("no se pudo lanzar python: {e}"))?;

    // espera con tiempo limite (60 s)
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    let salida = child.wait_with_output().ok();
                    let err = salida
                        .map(|o| String::from_utf8_lossy(&o.stderr).to_string())
                        .unwrap_or_default();
                    let primera = err.trim().lines().next().unwrap_or("").to_string();
                    let detalle = if primera.is_empty() {
                        String::new()
                    } else {
                        format!(": {primera}")
                    };
                    return Err(format!("el script termino con error{detalle}"));
                }
                break;
            }
            Ok(None) => {
                if std::time::Instant::now() > deadline {
                    let _ = child.kill();
                    return Err("el script no ha terminado en 60 s: se ha detenido".into());
                }
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
            Err(e) => return Err(format!("error esperando al script: {e}")),
        }
    }

    // ── salida ─────────────────────────────────────────────────────
    let raw_txt = std::fs::read_to_string(&output_path).map_err(|e| {
        format!("el script no escribio el fichero de salida ({e}): debe crear --output con un JSON")
    })?;
    let raw: serde_json::Value = serde_json::from_str(&raw_txt)
        .map_err(|e| format!("la salida del script no es un JSON valido: {e}"))?;
    let out = crate::engine::analysis::normalize_output(&raw);

    let db = state.db.lock();
    let id = crate::engine::analysis::store(&db, strategy_id, &script_path, &out, &contrato)?;
    drop(db);
    Ok(serde_json::json!({
        "id": id,
        "resultado": out,
        "input": contrato,
        "script": script_path,
    }))
}

/// Historial de analisis personalizados.
#[tauri::command]
pub fn list_custom_analyses(
    state: State<AppState>,
    strategy_id: Option<i64>,
    limit: Option<usize>,
) -> Result<serde_json::Value, String> {
    let db = state.db.lock();
    let rows = crate::engine::analysis::list(&db, strategy_id, limit.unwrap_or(50))?;
    Ok(serde_json::json!({ "rows": rows }))
}

/// Escribe un CSV con las barras de una estrategia (para scripts o para mirar).
#[tauri::command]
pub fn export_strategy_csv(
    app: AppHandle,
    state: State<AppState>,
    strategy_id: i64,
) -> Result<String, String> {
    let path: String = {
        let db = state.db.lock();
        db.query_row(
            "select df.file_path from backtest_runs b
             join data_files df on df.id = b.data_file_id
             where b.strategy_id = ?1 and b.mode = 'bars' order by b.id desc limit 1",
            q![strategy_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .unwrap_or_default()
    };
    if path.is_empty() {
        return Err("esta estrategia no tiene dataset cargado".into());
    }
    let bars = datastore::Qfn::read(std::path::Path::new(&path)).map_err(|e| e.to_string())?;
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("exports");
    std::fs::create_dir_all(&dir).ok();
    let nombre: String = {
        let db = state.db.lock();
        db.query_row("select name from strategies where id = ?1", q![strategy_id], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?
            .unwrap_or_else(|| format!("estrategia_{strategy_id}"))
    };
    let out = dir.join(format!("{nombre}_bars.csv"));
    let mut s = String::from("time,open,high,low,close,volume\n");
    for b in &bars {
        s.push_str(&format!("{},{},{},{},{},{}\n", b.time, b.open, b.high, b.low, b.close, b.volume));
    }
    std::fs::write(&out, s).map_err(|e| e.to_string())?;
    Ok(out.to_string_lossy().to_string())
}

/// Sugiere que estrategias meter en la cartera, con el motivo de cada descarte.
#[tauri::command]
pub fn suggest_portfolio(
    state: State<AppState>,
    candidate_ids: Vec<i64>,
    max_correlation: Option<f64>,
    max_members: Option<usize>,
) -> Result<serde_json::Value, String> {
    let db = state.db.lock();
    let mut ids: Vec<i64> = Vec::new();
    let mut nombres: Vec<(i64, String)> = Vec::new();
    let mut seqs: Vec<Vec<f64>> = Vec::new();
    let mut metricas: Vec<Option<crate::engine::types::Metrics>> = Vec::new();
    for id in &candidate_ids {
        let nombre: String = db
            .query_row("select name from strategies where id = ?1", q![*id], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?
            .unwrap_or_else(|| format!("#{id}"));
        if let Some(eq) = ops::stored_equity(&db, *id) {
            ids.push(*id);
            nombres.push((*id, nombre));
            seqs.push(eq);
            metricas.push(ops::stored_metrics(&db, *id));
        }
    }
    let max_corr = max_correlation.unwrap_or(0.7).clamp(0.0, 1.0);
    let max_mem = max_members.unwrap_or(8).clamp(2, 12);
    Ok(ops::suggest_portfolio(&ids, &nombres, &seqs, &metricas, max_corr, max_mem))
}

/// Perfil de riesgo de una estrategia: MAE/MFE, expectativa y capital diario.
#[tauri::command]
pub fn analyze_strategy_risk(
    state: State<AppState>,
    strategy_id: i64,
) -> Result<serde_json::Value, String> {
    let (core, bars_path, cfg) = {
        let db = state.db.lock();
        let core = load_core(&db, strategy_id)?;
        let path: String = db
            .query_row(
                "select df.file_path from backtest_runs b
                 join data_files df on df.id = b.data_file_id
                 where b.strategy_id = ?1 and b.mode = 'bars' order by b.id desc limit 1",
                q![strategy_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .unwrap_or_default();
        // la configuracion real del simbolo (pip, contrato, swap, spread por sesion)
        let cfg = cfg_for_symbol(&db, strategy_id);
        (core, path, cfg)
    };
    if bars_path.is_empty() {
        return Err("esta estrategia no tiene dataset cargado".into());
    }
    let bars = datastore::Qfn::read(std::path::Path::new(&bars_path)).map_err(|e| e.to_string())?;
    ops::risk_profile_rule(&bars, &core.effective_rule(&cfg), &cfg)
}

#[tauri::command]
pub fn get_settings(state: State<AppState>) -> Result<serde_json::Value, String> {
    let db = state.db.lock();
    let rows: std::collections::HashMap<String, serde_json::Value> = {
        let mut st = db.prepare("select key, value from app_settings").map_err(|e| e.to_string())?;
        let m = st.query_map([], |r| {
            let k: String = r.get(0)?;
            let v: String = r.get(1)?;
            Ok((k, serde_json::from_str::<serde_json::Value>(&v).unwrap_or(serde_json::Value::Null)))
        }).map_err(|e| e.to_string())?
        .filter_map(|r| r.ok()).collect();
        m
    };
    Ok(serde_json::to_value(rows).unwrap_or(serde_json::json!({})))
}

#[tauri::command]
pub fn update_settings(state: State<AppState>, key: String, value: serde_json::Value) -> Result<(), String> {
    let db = state.db.lock();
    db.execute(
        "insert into app_settings (key, value) values (?1, ?2)
         on conflict(key) do update set value = excluded.value",
        q![key, value.to_string()],
    ).map_err(|e| e.to_string())?;
    Ok(())
}

// uso de Arc importado para poder extender con state compartido en Fase 2
#[allow(dead_code)]
type _KeepArc = Arc<Mutex<Connection>>;

// ── pausa / reanudación de builds ─────────────────────────────────────

pub static PAUSE_BUILD: AtomicBool = AtomicBool::new(false);

#[tauri::command]
pub fn pause_build(state: State<AppState>, id: i64) -> Result<(), String> {
    PAUSE_BUILD.store(true, Ordering::Relaxed);
    let db = state.db.lock();
    db.execute("update builds set status = 'paused' where id = ?1", q![id]).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn resume_build(state: State<AppState>, id: i64) -> Result<(), String> {
    PAUSE_BUILD.store(false, Ordering::Relaxed);
    let db = state.db.lock();
    db.execute("update builds set status = 'running' where id = ?1 and status = 'paused'", q![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

// ── robustez / cartera: commands sobre el motor real (engine::ops) ────

use crate::engine::ops;

fn load_core(db: &Connection, strategy_id: i64) -> Result<ops::StrategyCore, String> {
    ops::load_strategy(db, strategy_id)?
        .ok_or_else(|| format!("estrategia {strategy_id} no encontrada"))
}

// ── Veredictos consolidados (tarjeta de robustez) ──────────────────
//
// Cuatro pruebas por estrategia: walk-forward, Monte Carlo (6 tests), SPP y
// perfil de optimización. Se calculan con el motor real, se guardan en
// `strategy_verdicts` y se recuperan sin recalcular.

struct VerdictContext {
    fingerprint: Option<String>,
    aviso: Option<String>,
    searched_on_is: bool,
    detail: Option<serde_json::Value>,
    core: Option<ops::StrategyCore>,
    cfg: EngineCfg,
    /// Por qué no hay veredicto vigente, en sencillo, cuando no lo hay.
    motivo_pendiente: String,
    run_dataset_id: Option<i64>,
}

fn verdict_context(db: &Connection, id: i64) -> VerdictContext {
    let cfg = cfg_for_symbol(db, id);
    let robust_detail: Option<String> = db
        .query_row("select robust_detail from strategies where id = ?1", q![id], |r| r.get(0))
        .optional().ok().flatten();
    let run_dataset_id: Option<i64> = db
        .query_row(
            "select data_file_id from backtest_runs where strategy_id = ?1 and mode = 'bars' order by id desc limit 1",
            q![id], |r| r.get(0),
        )
        .optional().ok().flatten();
    let core = ops::load_strategy(db, id).ok().flatten();
    let fingerprint = core.as_ref()
        .map(|core| crate::engine::verdicts::fingerprint(core, &cfg, run_dataset_id));
    let detail = robust_detail.as_deref()
        .and_then(|d| serde_json::from_str::<serde_json::Value>(d).ok());
    // Procedencia de la búsqueda estricta. Tres formas de constar, de la
    // más nueva a la más antigua:
    // 1. bloque «procedencia» explícito con huella coincidente;
    // 2. huella suelta en el detalle coincidente;
    // 3. legado del 2026-12-30: «calificado» con método vigente y el
    //    mismo dataset, generado antes de guardar huella/procedencia.
    //    «calificado» solo puede ser true si la búsqueda estricta solo
    //    leyó el entrenamiento, así que acredita la procedencia; al
    //    reconstruir se sella la huella actual para detectar cambios
    //    posteriores de regla, datos o configuración.
    let searched_on_is = detail.as_ref().map(|detail| {
        let base = detail["calificado"].as_bool() == Some(true)
            && detail["methodVersion"].as_i64() == Some(crate::engine::verdicts::ROBUSTNESS_VERSION)
            && run_dataset_id.is_some()
            && detail["datasetId"].as_i64() == run_dataset_id
            && fingerprint.is_some();
        if !base {
            return false;
        }
        let procedencia = &detail["procedencia"];
        if procedencia.is_object() {
            return procedencia["busquedaSoloEntrenamiento"].as_bool() == Some(true)
                && procedencia["validacionYHoldoutNoUsadosParaBuscar"].as_bool() == Some(true)
                && procedencia["methodVersion"].as_i64()
                    == Some(crate::engine::verdicts::ROBUSTNESS_VERSION)
                && procedencia["datasetId"].as_i64() == run_dataset_id
                && procedencia["fingerprint"].as_str() == fingerprint.as_deref();
        }
        match detail["fingerprint"].as_str() {
            Some(huella) => Some(huella) == fingerprint.as_deref(),
            None => true, // legado calificado sin huella: ver arriba
        }
    }).unwrap_or(false);
    let aviso = detail.as_ref().and_then(|detail| {
        let evaluados = detail["candidatosEvaluados"].as_u64()?;
        if evaluados > 1 {
            Some(format!(
                "Se probaron {evaluados} estrategias para encontrar esta. Cuantas más se prueban, más fácil es que alguna parezca buena solo por suerte; por eso hay validación OOS y holdout final."
            ))
        } else { None }
    });
    // Motivo en sencillo de la falta de veredicto (2026-12-30: el Banco
    // enseñaba «SIN EVIDENCIA» sin decir por qué, también en las guardadas
    // con robustez estricta).
    let motivo_pendiente = match &detail {
        Some(d) if d["calificado"].as_bool() == Some(true)
            && d["methodVersion"].as_i64() != Some(crate::engine::verdicts::ROBUSTNESS_VERSION) =>
            format!(
                "se calificó con un método de robustez antiguo (versión {}); pulsa «Calcular veredictos» para recalcularla con el método actual (versión {})",
                d["methodVersion"].as_i64().map(|v| v.to_string()).unwrap_or_else(|| "anterior".into()),
                crate::engine::verdicts::ROBUSTNESS_VERSION),
        Some(d) if d["calificado"].as_bool() == Some(true) && !searched_on_is =>
            "cambiaron la regla, los datos o la configuración desde que se calificó con robustez estricta, o la última corrida es de otro dataset; pulsa «Calcular veredictos» para recalcularla".to_string(),
        _ =>
            "se guardó sin superar la robustez estricta; pulsa «Calcular veredictos» para correr las cinco pruebas".to_string(),
    };
    VerdictContext {
        fingerprint, aviso, searched_on_is, detail, core, cfg, motivo_pendiente,
        run_dataset_id,
    }
}

/// Guarda las cinco filas de veredicto de una estrategia.
fn persist_verdict_rows(
    db: &Connection, id: i64, checks: &serde_json::Value,
    fingerprint: Option<&str>, now: i64,
) -> Result<(), String> {
    for key in ["walkForward", "monteCarlo", "spp", "perfil", "holdout"] {
        let c = &checks[key];
        db.execute(
            "insert into strategy_verdicts (strategy_id, check_key, estado, detalle, valor, calculado_en, method_version, fingerprint)
             values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            q![
                id, key,
                c["estado"].as_str().unwrap_or("pending"),
                c["detalle"].as_str().unwrap_or(""),
                c["valor"].as_f64(),
                now,
                crate::engine::verdicts::ROBUSTNESS_VERSION,
                fingerprint,
            ],
        ).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Sella la procedencia en el detalle guardado con la huella vigente.
/// Para las generadas antes de guardar huella/procedencia (legado
/// «calificado» del 2026-12-30) esto deja constancia durable y hace que
/// un cambio posterior de regla, datos o configuración se detecte en
/// vez de reutilizar la evidencia antigua.
fn sellar_procedencia(
    db: &Connection, id: i64, detail: &serde_json::Value,
    fingerprint: Option<&str>, run_dataset_id: Option<i64>,
) -> Result<(), String> {
    let Some(fingerprint) = fingerprint else { return Ok(()) };
    if detail["fingerprint"].as_str() == Some(fingerprint)
        && detail["procedencia"]["fingerprint"].as_str() == Some(fingerprint)
    {
        return Ok(());
    }
    let mut detail = detail.clone();
    detail["fingerprint"] = serde_json::json!(fingerprint);
    detail["procedencia"] = serde_json::json!({
        "busquedaSoloEntrenamiento": true,
        "validacionYHoldoutNoUsadosParaBuscar": true,
        "datasetId": run_dataset_id,
        "methodVersion": crate::engine::verdicts::ROBUSTNESS_VERSION,
        "fingerprint": fingerprint,
        "origen": "reconstruida_desde_calificado",
    });
    db.execute(
        "update strategies set robust_detail = ?1 where id = ?2",
        q![detail.to_string(), id],
    ).map_err(|e| e.to_string())?;
    Ok(())
}

/// Lee los veredictos ya calculados (cache) para las estrategias pedidas.
/// Solo valen si la huella coincide con la regla, los datos y la
/// configuración actuales; si no, «sin evidencia suficiente».
#[tauri::command]
pub fn get_strategy_verdicts(state: State<AppState>, strategy_ids: Vec<i64>) -> Result<serde_json::Value, String> {
    let db = state.db.lock();
    get_verdicts_registered(&db, &strategy_ids)
}

/// Lee los veredictos guardados; si una estrategia se guardó con robustez
/// estricta pero nadie escribió sus filas (pasaba hasta el 2026-12-30 y el
/// Banco la enseñaba «SIN EVIDENCIA»), las reconstruye desde el detalle de
/// la generación, calcula el holdout de verdad y las deja guardadas.
fn get_verdicts_registered(db: &Connection, strategy_ids: &[i64]) -> Result<serde_json::Value, String> {
    let mut rows: Vec<serde_json::Value> = Vec::new();
    for &id in strategy_ids {
        let name: Option<String> = db
            .query_row("select name from strategies where id = ?1", q![id], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        let ctx = verdict_context(db, id);
        let mut checks = serde_json::Map::new();
        let mut calculado_en: Option<i64> = None;
        let mut faltan = false;
        // Filas pendientes solo porque un cálculo anterior no reconoció
        // la procedencia (2026-12-30): no deben quedarse «SIN EVIDENCIA»
        // para siempre ni obligar a pulsar «Calcular evidencias».
        let mut pendiente_por_procedencia = false;
        for key in ["walkForward", "monteCarlo", "spp", "perfil", "holdout"] {
            let row: Option<(String, String, Option<f64>, i64)> = db
                .query_row(
                    "select estado, detalle, valor, calculado_en from strategy_verdicts
                     where strategy_id = ?1 and check_key = ?2 and method_version = ?3
                       and fingerprint = ?4
                     order by id desc limit 1",
                    q![id, key, crate::engine::verdicts::ROBUSTNESS_VERSION, ctx.fingerprint],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            match row {
                Some((estado, detalle, valor, ts)) => {
                    if estado == "pending"
                        && (detalle.contains("no consta que los parámetros se buscaran")
                            || detalle.contains("el holdout solo vale si la búsqueda no lo leyó"))
                    {
                        pendiente_por_procedencia = true;
                    }
                    calculado_en = Some(ts);
                    checks.insert(key.to_string(), serde_json::json!({
                        "estado": estado, "detalle": detalle, "valor": valor,
                    }));
                }
                None => {
                    faltan = true;
                    checks.insert(key.to_string(), serde_json::json!({
                        "estado": "pending",
                        "detalle": format!("sin evidencia suficiente: {}", ctx.motivo_pendiente),
                        "valor": serde_json::Value::Null,
                    }));
                }
            }
        }
        let mut checks = serde_json::Value::Object(checks);
        if (faltan || pendiente_por_procedencia) && ctx.searched_on_is {
            if let (Some(detail), Some(core)) = (&ctx.detail, &ctx.core) {
                let holdout = crate::engine::verdicts::holdout_check(core, &ctx.cfg);
                checks = crate::engine::verdicts::from_qualified_detail(detail, holdout);
                let now = now_ts();
                persist_verdict_rows(db, id, &checks, ctx.fingerprint.as_deref(), now)?;
                sellar_procedencia(
                    db, id, detail, ctx.fingerprint.as_deref(), ctx.run_dataset_id)?;
                calculado_en = Some(now);
            }
        }
        rows.push(serde_json::json!({
            "strategyId": id,
            "nombre": name.unwrap_or_else(|| format!("#{id}")),
            "checks": checks,
            "overall": crate::engine::verdicts::overall(&checks),
            "calculadoEn": calculado_en,
            "avisoComparaciones": ctx.aviso,
        }));
    }
    Ok(serde_json::json!({ "rows": rows }))
}

/// Calcula (y guarda) los veredictos de las estrategias pedidas.
#[tauri::command(async)]
pub fn compute_strategy_verdicts(state: State<AppState>, strategy_ids: Vec<i64>) -> Result<serde_json::Value, String> {
    let mut guard = state.db.lock();
    let db = &mut *guard;
    let mut rows: Vec<serde_json::Value> = Vec::new();
    for id in strategy_ids {
        // cada estrategia con la configuracion de SU simbolo
        let cfg = cfg_for_symbol(db, id);
        let name: Option<String> = db
            .query_row("select name from strategies where id = ?1", q![id], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        let ctx = verdict_context(db, id);
        let (fingerprint, aviso, searched_on_is) =
            (ctx.fingerprint.clone(), ctx.aviso.clone(), ctx.searched_on_is);
        let checks = match ops::load_strategy(db, id) {
            Ok(Some(core)) => crate::engine::verdicts::for_strategy(&core, &cfg, searched_on_is),
            Ok(None) => return Err(format!("estrategia {id} no encontrada")),
            Err(e) => {
                let p = serde_json::json!({
                    "estado": "pending", "detalle": e, "valor": serde_json::Value::Null,
                });
                serde_json::json!({
                    "walkForward": p, "monteCarlo": p, "spp": p, "perfil": p, "holdout": p,
                })
            }
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        persist_verdict_rows(db, id, &checks, fingerprint.as_deref(), now)?;
        if searched_on_is {
            if let Some(detail) = &ctx.detail {
                sellar_procedencia(
                    db, id, detail, fingerprint.as_deref(), ctx.run_dataset_id)?;
            }
        }
        rows.push(serde_json::json!({
            "strategyId": id,
            "nombre": name.unwrap_or_else(|| format!("#{id}")),
            "checks": checks,
            "overall": crate::engine::verdicts::overall(&checks),
            "calculadoEn": now,
            "avisoComparaciones": aviso,
        }));
    }
    drop(guard);
    Ok(serde_json::json!({ "rows": rows }))
}


// ── Editor sin código: guardar de verdad ───────────────────────────
//
// El editor expone exactamente las reglas que el motor ejecuta. Al guardar:
// 1) se persiste la regla (plantilla + parametros + logico),
// 2) se vuelve a correr el backtest sobre el dataset de la estrategia,
// 3) se guarda la corrida nueva (metricas, equity y corte out-of-sample).
// Asi lo que se ve en pantalla es el resultado de la regla guardada.

#[tauri::command(async)]
pub fn save_strategy_logic(
    state: State<AppState>,
    strategy_id: i64,
    template_id: i64,
    params: Vec<f64>,
    logic: serde_json::Value,
) -> Result<serde_json::Value, String> {
    if params.len() != 3 {
        return Err("la regla necesita exactamente 3 parametros".into());
    }
    let template = Template::from_id(template_id)
        .ok_or_else(|| format!("plantilla {template_id} no soportada por el motor"))?;
    let p: [f64; 3] = [params[0], params[1], params[2]];

    let (dataset_path, data_file_id, engine_cfg) = {
        let db = state.db.lock();
        let (dataset_path, cfg_raw, data_file_id): (String, String, i64) = {
            db.query_row(
                "select df.file_path, b.engine_cfg, b.data_file_id
                 from strategies s
                 join backtest_runs b on b.id = (
                    select id from backtest_runs where strategy_id = s.id and mode = 'bars' order by id desc limit 1)
                 join data_files df on df.id = b.data_file_id
                 where s.id = ?1",
                q![strategy_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .ok_or(format!(
                "estrategia {strategy_id} sin dataset asociado: importa el CSV antes de editar"
            ))?
        };
        let cfg: EngineCfg = serde_json::from_str(&cfg_raw).unwrap_or_default();
        (dataset_path, data_file_id, cfg)
    };

    let db = state.db.lock();
    ops::save_logic(
        &db,
        std::path::Path::new(&dataset_path),
        data_file_id,
        &engine_cfg,
        strategy_id,
        template,
        p,
        &logic,
    )
}


/// Guarda una regla común editada (1..=3 condiciones). La validación es la
/// del núcleo: más de 3 condiciones se rechaza aquí igual que en el
/// generador y el exportador, venga de donde venga.
#[tauri::command(async)]
pub fn save_strategy_rule(
    state: State<AppState>,
    strategy_id: i64,
    rule: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let rule: Rule = serde_json::from_value(rule)
        .map_err(|e| format!("la regla no se entiende: {e}"))?;
    rule.validate()?;
    let (dataset_path, data_file_id, engine_cfg) = {
        let db = state.db.lock();
        let (dataset_path, cfg_raw, data_file_id): (String, String, i64) = db
            .query_row(
                "select df.file_path, b.engine_cfg, b.data_file_id
                 from strategies s
                 join backtest_runs b on b.id = (
                    select id from backtest_runs where strategy_id = s.id and mode = 'bars' order by id desc limit 1)
                 join data_files df on df.id = b.data_file_id
                 where s.id = ?1",
                q![strategy_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .ok_or(format!(
                "estrategia {strategy_id} sin dataset asociado: importa el CSV antes de editar"
            ))?;
        let cfg: EngineCfg = serde_json::from_str(&cfg_raw).unwrap_or_default();
        (dataset_path, data_file_id, cfg)
    };
    let db = state.db.lock();
    ops::save_logic_rule(
        &db,
        std::path::Path::new(&dataset_path),
        data_file_id,
        &engine_cfg,
        strategy_id,
        &rule,
    )
}

// ── Historial de analisis ─────────────────────────────────────────────
//
// Cada analisis deja registro con su veredicto y sus metricas, para poder
// comparar el antes y el despues de cambiar una regla.

/// Registra una corrida (si falla, no interrumpe el analisis: el historial es
/// informativo, el resultado del comando es lo importante).
fn record_run(
    db: &Connection,
    strategy_id: i64,
    kind: &str,
    verdict: &str,
    label: &str,
    metrics: serde_json::Value,
    params: serde_json::Value,
    detail: &serde_json::Value,
) {
    let _ = crate::engine::history::record(db, strategy_id, kind, verdict, label, &metrics, &params, detail);
}

/// Extrae un conjunto plano de metricas de un objeto de resultado.
fn pick_metrics(src: &serde_json::Value, keys: &[&str]) -> serde_json::Value {
    let mut out = serde_json::Map::new();
    for k in keys {
        if let Some(v) = src.get(*k) {
            out.insert((*k).to_string(), v.clone());
        }
    }
    serde_json::Value::Object(out)
}

#[tauri::command]
pub fn list_analysis_runs(
    state: State<AppState>,
    strategy_id: Option<i64>,
    kind: Option<String>,
    limit: Option<usize>,
) -> Result<serde_json::Value, String> {
    let db = state.db.lock();
    let lim = limit.unwrap_or(200).clamp(1, 1000);
    let rows = crate::engine::history::list(&db, strategy_id, kind.as_deref(), lim)?;

    // anade a cada fila el delta frente a la corrida anterior del mismo tipo
    let mut out: Vec<serde_json::Value> = Vec::new();
    for r in rows {
        let sid = r["strategyId"].as_i64().unwrap_or(0);
        let k = r["kind"].as_str().unwrap_or("");
        let id = r["id"].as_i64().unwrap_or(0);
        let mut row = r.clone();
        match crate::engine::history::previous_of(&db, sid, k, id) {
            Ok(Some(prev)) => {
                let cmp = crate::engine::history::compare(&row, &serde_json::json!({ "metrics": prev }));
                row["comparacion"] = cmp["metricas"].clone();
                row["hayPrevia"] = serde_json::Value::Bool(true);
            }
            _ => {
                row["comparacion"] = serde_json::Value::Array(vec![]);
                row["hayPrevia"] = serde_json::Value::Bool(false);
            }
        }
        out.push(row);
    }
    Ok(serde_json::json!({
        "rows": out,
        "kinds": crate::engine::history::KINDS
            .iter()
            .map(|k| serde_json::json!({ "key": k, "label": crate::engine::history::kind_label(k) }))
            .collect::<Vec<_>>(),
    }))
}

#[tauri::command]
pub fn delete_analysis_run(state: State<AppState>, id: i64) -> Result<bool, String> {
    let db = state.db.lock();
    crate::engine::history::delete(&db, id)
}

#[tauri::command(async)]
pub fn run_retest(
    state: State<AppState>,
    strategy_ids: Vec<i64>,
    symbol_ids: Vec<i64>,
    timeframe: String,
    periodos: Option<usize>,
) -> Result<serde_json::Value, String> {
    let db = state.db.lock();

    // datos de cada mercado destino (si no hay dataset, se marca "sin datos")
    let mut mercados: Vec<(i64, String, Option<Vec<Bar>>)> = Vec::new();
    for sid in &symbol_ids {
        let path: Option<String> = db
            .query_row(
                "select file_path from data_files
                 where symbol_id = ?1 and timeframe = ?2 and status = 'ready'
                 order by n_bars desc limit 1",
                q![sid, timeframe],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let nombre: String = db
            .query_row("select name from symbols where id = ?1", q![sid], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?
            .unwrap_or_else(|| format!("#{sid}"));
        let bars = match path {
            Some(p) => Qfn::read(std::path::Path::new(&p)).ok(),
            None => None,
        };
        mercados.push((*sid, nombre, bars));
    }

    let mut rows: Vec<serde_json::Value> = Vec::new();
    for id in strategy_ids {
        let orig = ops::stored_metrics(&db, id);
        let core = load_core(&db, id);
        // cada estrategia se mide con la configuracion de SU simbolo
        let cfg = cfg_for_symbol(&db, id);

        // 1) out-of-sample dentro de su propio mercado, en k periodos
        let k = periodos.unwrap_or(1).clamp(1, 12);
        let origen = match &core {
            Ok(c) => match ops::retest_periods_rule(&c.bars, &c.effective_rule(&cfg), &cfg, k) {
                Ok(v) => {
                    // el primer periodo OOS es el que se muestra como "retest"
                    let primer = v["periodos"].as_array().and_then(|ps| ps.first().cloned());
                    serde_json::json!({
                        "original": orig.as_ref().map(ops::metrics_json),
                        "retest": primer.as_ref().map(|p| p["metrics"].clone()).unwrap_or(serde_json::Value::Null),
                        "verdict": primer.as_ref().map(|p| p["verdict"].clone()).unwrap_or(serde_json::json!("fail")),
                        "note": primer.as_ref().map(|p| p["nota"].clone()).unwrap_or(serde_json::json!("")),
                        "periodos": v["periodos"].clone(),
                        "consistencia": v["consistencia"].clone(),
                    })
                }
                Err(e) => serde_json::json!({
                    "original": orig.as_ref().map(ops::metrics_json),
                    "retest": serde_json::Value::Null, "verdict": "fail", "note": e,
                    "periodos": serde_json::Value::Array(vec![]),
                    "consistencia": serde_json::json!({
                        "verdict": "fail", "detalle": "no se pudo evaluar", "pasados": 0, "total": k,
                    }),
                }),
            },
            Err(e) => serde_json::json!({
                "original": orig.as_ref().map(ops::metrics_json),
                "retest": serde_json::Value::Null, "verdict": "fail", "note": e,
            }),
        };

        // 2) la misma regla en cada mercado destino
        let mut celdas: Vec<serde_json::Value> = Vec::new();
        let mut veredictos: Vec<(String, String)> = Vec::new();
        for (sid, nombre, bars) in &mercados {
            let celda = match (core.as_ref(), bars) {
                (Ok(c), Some(b)) => match ops::retest_on_market_rule(b, &c.effective_rule(&cfg), &cfg) {
                    Ok(v) => serde_json::json!({
                        "symbolId": sid, "simbolo": nombre,
                        "verdict": v["verdict"], "nota": v["nota"],
                        "retest": v["retest"], "nBars": v["nBars"],
                    }),
                    Err(e) => serde_json::json!({
                        "symbolId": sid, "simbolo": nombre, "verdict": "fail",
                        "nota": e, "retest": serde_json::Value::Null,
                    }),
                },
                (_, None) => serde_json::json!({
                    "symbolId": sid, "simbolo": nombre, "verdict": "sin datos",
                    "nota": format!("sin datos de {nombre} en {timeframe}"),
                    "retest": serde_json::Value::Null,
                }),
                (Err(e), _) => serde_json::json!({
                    "symbolId": sid, "simbolo": nombre, "verdict": "fail",
                    "nota": e.to_string(), "retest": serde_json::Value::Null,
                }),
            };
            veredictos.push((nombre.clone(), celda["verdict"].as_str().unwrap_or("fail").to_string()));
            celdas.push(celda);
        }

        let resumen = ops::verdict_mercados(&veredictos);
        let m = pick_metrics(&origen["retest"], &["netProfit", "profitFactor", "maxDD", "nTrades"]);
        let mut metricas = m.as_object().cloned().unwrap_or_default();
        metricas.insert("mercados".into(), serde_json::json!(resumen["mercadosConDatos"]));
        metricas.insert("sobrevive".into(), serde_json::json!(resumen["pass"]));
        let mercados_nombre: Vec<String> = mercados.iter().map(|(_, n, _)| n.clone()).collect();
        record_run(
            &db, id, "retest",
            resumen["verdict"].as_str().unwrap_or("pending"),
            &format!("{} · {}", mercados_nombre.join(", "), timeframe),
            serde_json::Value::Object(metricas),
            serde_json::json!({ "simbolos": mercados_nombre, "timeframe": timeframe }),
            &serde_json::json!({ "origen": origen, "mercados": celdas, "resumen": resumen }),
        );
        rows.push(serde_json::json!({
            "strategyId": id,
            "origen": origen,
            "mercados": celdas,
            "resumen": resumen,
        }));
    }
    drop(db);
    Ok(serde_json::json!({
        "timeframe": timeframe,
        "mercados": mercados.iter().map(|(id, n, b)| serde_json::json!({
            "symbolId": id, "simbolo": n, "conDatos": b.is_some(),
        })).collect::<Vec<_>>(),
        "rows": rows,
    }))
}

#[tauri::command(async)]
pub fn run_improver(state: State<AppState>, strategy_id: i64) -> Result<serde_json::Value, String> {
    let db = state.db.lock();
    let core = load_core(&db, strategy_id)?;
    let mut v = ops::improver(&core, &EngineCfg::default())?;
    v["strategyId"] = strategy_id.into();
    // historial: la mejor variante y cuanto mejora
    let mejor = v["variants"]
        .as_array()
        .and_then(|vs| vs.iter().max_by(|a, b| {
            a["improvement"].as_f64().unwrap_or(f64::MIN)
                .partial_cmp(&b["improvement"].as_f64().unwrap_or(f64::MIN))
                .unwrap_or(std::cmp::Ordering::Equal)
        }))
        .cloned();
    let improvement = mejor.as_ref().and_then(|m| m["improvement"].as_f64()).unwrap_or(0.0);
    let verdict = if improvement > 0.0 { "pass" } else { "warn" };
    let metricas = pick_metrics(
        mejor.as_ref().map(|m| &m["metrics"]).unwrap_or(&serde_json::Value::Null),
        &["netProfit", "profitFactor", "maxDD", "nTrades"],
    );
    let mut metricas = metricas.as_object().cloned().unwrap_or_default();
    metricas.insert("mejora".into(), serde_json::json!((improvement * 100.0).round() / 100.0));
    record_run(
        &db, strategy_id, "improver", verdict,
        v["bestVariant"].as_str().unwrap_or("sin mejora"),
        serde_json::Value::Object(metricas),
        serde_json::json!({}),
        &v,
    );
    drop(db);
    Ok(v)
}

#[tauri::command(async)]
pub fn run_optimizer(state: State<AppState>, strategy_id: i64, param_a: String, param_b: String, steps: i64, kind: String) -> Result<serde_json::Value, String> {
    // (el registro del historial se anade al final de la funcion)
    let db = state.db.lock();
    let core = load_core(&db, strategy_id)?;
    let g = ops::run_grid(&core, &EngineCfg::default(), steps as usize, &kind)?;
    let slots = ops::rule_param_slots(&core.rule);
    let param_a = slots.first().map(|s| s.3.clone()).unwrap_or(param_a);
    let param_b = slots.get(1).map(|s| s.3.clone()).unwrap_or(param_b);
    // historial: la mejor combinacion de la rejilla
    let best = g["best"].clone();
    let score = if kind == "wf" {
        best["wfe"].as_f64().unwrap_or(0.0)
    } else {
        best["pf"].as_f64().unwrap_or(0.0)
    };
    let (verdict, metrics) = if kind == "wf" {
        let verdict = if score >= 50.0 { "pass" } else if score >= 35.0 { "warn" } else { "fail" };
        (verdict, pick_metrics(&best, &["wfe", "maxDD", "a", "b"]))
    } else {
        let verdict = if score >= 1.15 { "pass" } else if score >= 0.95 { "warn" } else { "fail" };
        (verdict, pick_metrics(&best, &["pf", "maxDD", "a", "b"]))
    };
    record_run(
        &db, strategy_id, "optimizer", verdict,
        &format!("{} = {} · {} = {}", param_a, best["a"], param_b, best["b"]),
        metrics,
        serde_json::json!({ "paramA": param_a, "paramB": param_b, "steps": steps, "kind": kind }),
        &serde_json::json!({ "aValues": g["aValues"], "bValues": g["bValues"], "best": best }),
    );
    drop(db);
    Ok(serde_json::json!({
        "strategyId": strategy_id, "kind": kind,
        "paramA": param_a, "paramB": param_b,
        "aValues": g["aValues"], "bValues": g["bValues"],
        "cells": g["cells"], "best": g["best"],
    }))
}

#[tauri::command(async)]
pub fn run_wfm(state: State<AppState>, strategy_id: i64, a: String, b: String, steps: i64) -> Result<serde_json::Value, String> {
    let db = state.db.lock();
    let core = load_core(&db, strategy_id)?;
    let cfg = cfg_for_symbol(&db, strategy_id);
    let g = ops::run_grid(&core, &cfg, steps as usize, "wf")?;
    // historial: la mejor celda de la matriz y su veredicto
    let best = g["best"].clone();
    let verdict = best["verdict"].as_str().unwrap_or("pending").to_string();
    let metricas = pick_metrics(&best, &["wfe", "a", "b"]);

    let (cut, validation_end) = crate::engine::ops::segment_bounds(core.bars.len());
    let mut regla_best = core.effective_rule(&cfg);
    let slots = crate::engine::ops::rule_param_slots(&regla_best);
    if slots.len() >= 2 {
        let a = best["a"].as_f64().ok_or("la mejor celda WF no contiene el parámetro A")?.max(2.0);
        let b = best["b"].as_f64().ok_or("la mejor celda WF no contiene el parámetro B")?.max(2.0);
        regla_best = crate::engine::ops::rule_with_param(&regla_best, 0, a).unwrap_or(regla_best);
        regla_best = crate::engine::ops::rule_with_param(&regla_best, 1, b).unwrap_or(regla_best);
    }
    let is = crate::engine::backtest::run_rule_range(&core.bars, &regla_best, &cfg, 0, cut).unwrap_or_default();
    let oos_bars = &core.bars[cut..validation_end];
    let oos = crate::engine::backtest::run_rule_range(&core.bars, &regla_best, &cfg, cut, validation_end).unwrap_or_default();
    let oos_years = match (oos_bars.first(), oos_bars.last()) {
        (Some(first), Some(last)) => {
            (last.time.saturating_sub(first.time) as f64 / 31_557_600.0).max(0.0)
        }
        _ => 0.0,
    };
    let (peak_is, _) = equity_peak_and_max_drawdown(
        is.trades.iter().map(|trade| trade.profit),
        cfg.initial_balance,
    );
    let (_, max_dd_oos) = equity_peak_and_max_drawdown(
        oos.trades.iter().map(|trade| trade.profit),
        cfg.initial_balance,
    );
    let oos_trades = oos.trades.len();
    let (insufficient_oos, stopped) =
        wfm_validation_flags(oos_trades, oos_years, peak_is, max_dd_oos);
    let verdict = if insufficient_oos { "pending".to_string() } else { verdict };

    record_run(
        &db, strategy_id, "wf_matrix", &verdict,
        &format!("{} x {}", a, b),
        metricas,
        serde_json::json!({ "paramA": a, "paramB": b, "steps": steps }),
        &serde_json::json!({ "aValues": g["aValues"], "bValues": g["bValues"], "best": best }),
    );
    drop(db);
    Ok(serde_json::json!({
        "strategyId": strategy_id, "paramA": a, "paramB": b,
        "aValues": g["aValues"], "bValues": g["bValues"], "cells": g["cells"],
        "insufficientOos": insufficient_oos,
        "oosTradesApprox": oos_trades,
        "oosYearsApprox": (oos_years * 10.0).round() / 10.0,
        "stopped": stopped,
    }))
}

fn equity_peak_and_max_drawdown(
    profits: impl Iterator<Item = f64>,
    initial_balance: f64,
) -> (f64, f64) {
    let mut balance = initial_balance;
    let mut peak = initial_balance;
    let mut max_drawdown = 0.0_f64;
    for profit in profits {
        balance += profit;
        peak = peak.max(balance);
        max_drawdown = max_drawdown.max(peak - balance);
    }
    (peak, max_drawdown)
}

fn wfm_validation_flags(
    oos_trades: usize,
    oos_years: f64,
    peak_is: f64,
    max_dd_oos: f64,
) -> (bool, bool) {
    let insufficient_oos = oos_trades < 30 || oos_years < 1.0;
    let stopped = peak_is > 0.0 && max_dd_oos / peak_is > 0.8;
    (insufficient_oos, stopped)
}

#[tauri::command(async)]
pub fn run_spp(state: State<AppState>, strategy_id: i64) -> Result<serde_json::Value, String> {
    let db = state.db.lock();
    let core = load_core(&db, strategy_id)?;
    let mut v = ops::spp(&core, &EngineCfg::default())?;
    v["strategyId"] = strategy_id.into();
    // historial: el impacto maximo de las permutaciones
    let peor = v["results"]
        .as_array()
        .map(|rs| rs.iter().filter_map(|r| r["impactPct"].as_f64()).fold(0.0_f64, f64::max))
        .unwrap_or(0.0);
    let verdict = v["overall"].as_str().unwrap_or("pending");
    record_run(
        &db, strategy_id, "spp", verdict,
        &format!("impacto maximo {peor:.1} %"),
        serde_json::json!({ "impactoMax": (peor * 10.0).round() / 10.0 }),
        serde_json::json!({}),
        &v,
    );
    drop(db);
    Ok(v)
}

#[tauri::command]
pub async fn run_mc_suite(
    state: State<'_, AppState>,
    strategy_id: i64,
    tests: Vec<String>,
) -> Result<serde_json::Value, String> {
    let core = {
        let db = state.db.lock();
        load_core(&db, strategy_id)?
    };
    let tests_for_history = tests.clone();
    let mut v = tauri::async_runtime::spawn_blocking(move || {
        ops::mc_suite(&core, &EngineCfg::default(), &tests, 100)
    })
    .await
    .map_err(|e| format!("Falló la tarea de Monte Carlo: {e}"))??;
    v["strategyId"] = strategy_id.into();
    // historial: cuantas pruebas se superaron y la tasa media
    let res = v["results"].as_array().cloned().unwrap_or_default();
    let total = res.len();
    let pasadas = res.iter().filter(|r| r["passed"] == true).count();
    let media = if total == 0 {
        0.0
    } else {
        res.iter().filter_map(|r| r["passRate"].as_f64()).sum::<f64>() / total as f64
    };
    let verdict = if total > 0 && pasadas == total {
        "pass"
    } else if pasadas > 0 {
        "warn"
    } else {
        "fail"
    };
    let db = state.db.lock();
    record_run(
        &db, strategy_id, "monte_carlo", verdict,
        &format!("{pasadas}/{total} pruebas superadas"),
        serde_json::json!({
            "pruebas": total,
            "superadas": pasadas,
            "tasaMedia": (media * 100.0).round() / 100.0,
        }),
        serde_json::json!({ "tests": tests_for_history }),
        &v,
    );
    drop(db);
    Ok(v)
}

// ── Cartera: ponderacion y persistencia ────────────────────────────

/// Calculo de cartera con un modelo de ponderacion.
///
/// Devuelve por miembro: volatilidad, peso, peso en % y contribucion al riesgo;
/// y el resumen de la cartera (volatilidad, drawdown maximo, beneficio neto).
fn portfolio_calc(
    db: &Connection,
    strategy_ids: &[i64],
    model: &str,
    custom: &[f64],
) -> serde_json::Value {
    let mut ids: Vec<i64> = Vec::new();
    let mut seqs: Vec<Vec<f64>> = Vec::new();
    for id in strategy_ids {
        if let Some(eq) = ops::stored_equity(db, *id) {
            ids.push(*id);
            seqs.push(eq);
        }
    }
    let n = ids.len();
    if n == 0 {
        return serde_json::json!({ "model": model, "miembros": [], "combinada": serde_json::Value::Null });
    }
    let matrix = ops::corr_matrix(&seqs);
    let w = ops::weights(model, &seqs, custom);
    let rc = ops::risk_contributions(&seqs, &w);
    let combinada = ops::weighted_equity(&seqs, &w);
    let dd = ops::max_dd_pct(&combinada);
    let vol = ops::volatility(&combinada);

    let mut miembros: Vec<serde_json::Value> = Vec::new();
    for (k, id) in ids.iter().enumerate() {
        let m = ops::stored_metrics(db, *id);
        let nombre: String = db
            .query_row("select name from strategies where id = ?1", q![*id], |r| r.get(0))
            .unwrap_or_else(|_| format!("#{id}"));
        let avg_corr = if n > 1 {
            let off: Vec<f64> = matrix[k].iter().enumerate()
                .filter(|(i, _)| *i != k).map(|(_, v)| *v).collect();
            (ops::mean(&off)).max(0.0)
        } else { 0.0 };
        miembros.push(serde_json::json!({
            "strategyId": id,
            "nombre": nombre,
            "metrics": m.as_ref().map(ops::metrics_json),
            "correlation": avg_corr,
            "volatility": (ops::volatility(&seqs[k]) * 100.0 * 100.0).round() / 100.0,
            "weight": (w[k] * 1000.0).round() / 1000.0,
            "weightPct": (w[k] * 100.0 * 10.0).round() / 10.0,
            "riskContribution": (rc[k] * 10.0).round() / 10.0,
        }));
    }
    // metricas de la cartera combinada
    let net = if let Some(first) = seqs.first() {
        let ini = first.first().copied().unwrap_or(0.0);
        let fin = combinada.last().copied().unwrap_or(0.0);
        ((fin - ini) * 100.0).round() / 100.0
    } else { 0.0 };
    serde_json::json!({
        "model": model,
        "modelLabel": ops::model_label(model),
        "miembros": miembros,
        "combinada": {
            "equity": combinada,
            "maxDD": (dd * 10.0).round() / 10.0,
            "netProfit": net,
            "volatility": (vol * 100.0 * 100.0).round() / 100.0,
        },
        "portfolioVol": (vol * 100.0 * 100.0).round() / 100.0,
    })
}

/// Calcula la cartera con el modelo pedido y **guarda la corrida**.
#[tauri::command]
pub fn run_portfolio_weighting(
    state: State<AppState>,
    strategy_ids: Vec<i64>,
    model: Option<String>,
    custom_weights: Option<Vec<f64>>,
) -> Result<serde_json::Value, String> {
    let m = model.unwrap_or_else(|| "equal_vol".to_string());
    if !ops::MODELS.contains(&m.as_str()) {
        return Err(format!("modelo de ponderacion desconocido: '{m}'"));
    }
    let custom = custom_weights.unwrap_or_default();
    let db = state.db.lock();
    let calc = portfolio_calc(&db, &strategy_ids, &m, &custom);
    let ids: Vec<i64> = calc["miembros"]
        .as_array()
        .map(|ms| ms.iter().filter_map(|x| x["strategyId"].as_i64()).collect())
        .unwrap_or_default();
    let pesos: Vec<f64> = calc["miembros"]
        .as_array()
        .map(|ms| ms.iter().filter_map(|x| x["weight"].as_f64()).collect())
        .unwrap_or_default();
    let now = now_ts();
    db.execute(
        "insert into portfolio_runs (model, strategy_ids, weights, metrics, detail, created_at)
         values (?1, ?2, ?3, ?4, ?5, ?6)",
        q![
            m,
            serde_json::to_string(&ids).unwrap_or_default(),
            serde_json::to_string(&pesos).unwrap_or_default(),
            serde_json::to_string(&calc["combinada"]).unwrap_or_default(),
            serde_json::to_string(&calc["miembros"]).unwrap_or_default(),
            now,
        ],
    )
    .map_err(|e| e.to_string())?;
    let run_id = db.last_insert_rowid();
    drop(db);
    Ok(serde_json::json!({ "runId": run_id, "resultado": calc }))
}

/// Historial de corridas de cartera.
#[tauri::command]
pub fn list_portfolio_runs(state: State<AppState>, limit: Option<usize>) -> Result<serde_json::Value, String> {
    let db = state.db.lock();
    let lim = limit.unwrap_or(50).clamp(1, 500);
    let mut stmt = db.prepare(
        "select id, model, strategy_ids, weights, metrics, created_at
         from portfolio_runs order by id desc limit ?1").map_err(|e| e.to_string())?;
    let rows = stmt.query_map(q![lim as i64], |r| {
        Ok(serde_json::json!({
            "id": r.get::<_, i64>(0)?,
            "model": r.get::<_, String>(1)?,
            "modelLabel": ops::model_label(&r.get::<_, String>(1)?),
            "strategyIds": r.get::<_, Option<String>>(2)?.and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()).unwrap_or(serde_json::Value::Null),
            "weights": r.get::<_, Option<String>>(3)?.and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()).unwrap_or(serde_json::Value::Null),
            "metrics": r.get::<_, Option<String>>(4)?.and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok()).unwrap_or(serde_json::Value::Null),
            "createdAt": r.get::<_, i64>(5)?,
        }))
    }).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for r in rows { out.push(r.map_err(|e| e.to_string())?); }
    Ok(serde_json::json!({ "rows": out }))
}

#[tauri::command]
pub fn get_correlation_matrix(state: State<AppState>, strategy_ids: Vec<i64>) -> Result<serde_json::Value, String> {
    let db = state.db.lock();
    let mut ids: Vec<i64> = Vec::new();
    let mut seqs: Vec<Vec<f64>> = Vec::new();
    for id in strategy_ids {
        if let Some(eq) = ops::stored_equity(&db, id) {
            ids.push(id);
            seqs.push(eq);
        }
    }
    let m = ops::corr_matrix(&seqs);
    drop(db);
    Ok(serde_json::json!({ "ids": ids, "values": m }))
}

#[tauri::command]
pub fn get_portfolio_equity(state: State<AppState>, strategy_ids: Vec<i64>) -> Result<serde_json::Value, String> {
    let db = state.db.lock();
    let mut members = Vec::new();
    let mut seqs: Vec<Vec<f64>> = Vec::new();
    for id in strategy_ids {
        if let Some(eq) = ops::stored_equity(&db, id) {
            members.push(serde_json::json!({ "strategyId": id, "equity": eq }));
            seqs.push(eq);
        }
    }
    let combined = ops::mean_equity(&seqs);
    drop(db);
    Ok(serde_json::json!({ "members": members, "combined": combined }))
}

#[tauri::command]
pub fn get_portfolio_results(state: State<AppState>, strategy_ids: Vec<i64>) -> Result<serde_json::Value, String> {
    let db = state.db.lock();
    let mut ids: Vec<i64> = Vec::new();
    let mut seqs: Vec<Vec<f64>> = Vec::new();
    for id in &strategy_ids {
        if let Some(eq) = ops::stored_equity(&db, *id) {
            ids.push(*id);
            seqs.push(eq);
        }
    }
    let matrix = ops::corr_matrix(&seqs);
    let n = ids.len();
    let mut members: Vec<serde_json::Value> = Vec::new();
    for (k, id) in ids.iter().enumerate() {
        let m = ops::stored_metrics(&db, *id);
        // correlación media de esta estrategia con el resto (excluye la diagonal)
        let avg_corr = if n > 1 {
            let off: Vec<f64> = matrix[k].iter().enumerate()
                .filter(|(i, _)| *i != k).map(|(_, v)| *v).collect();
            (ops::mean(&off)).max(0.0)
        } else { 0.0 };
        members.push(serde_json::json!({
            "strategyId": id,
            "metrics": m.as_ref().map(ops::metrics_json),
            "correlation": avg_corr,
            "weight": (100.0 / n.max(1) as f64),
            "verdict": if avg_corr >= 0.75 { "warn" } else { "pass" },
        }));
    }
    let combined = ops::mean_equity(&seqs);
    let combined_dd = ops::max_dd_pct(&combined);
    let max_member_dd = seqs.iter().map(|s| ops::max_dd_pct(s)).fold(0.0f64, f64::max);
    let combined_net: f64 = members.iter()
        .filter_map(|mv| mv["metrics"].as_object().and_then(|mo| mo.get("netProfit").and_then(|x| x.as_f64())))
        .sum();
    let sharpe_c = ops::sharpe(&ops::returns_of(&combined));
    drop(db);
    Ok(serde_json::json!({
        "members": members,
        "combinedEquity": combined,
        "totals": {
            "netProfit": combined_net,
            "maxDD": combined_dd,
            "sharpe": sharpe_c,
            "diversification": if max_member_dd > 0.001 { (1.0 - combined_dd / max_member_dd).max(0.0) } else { 0.0 },
        },
    }))
}

#[tauri::command]
pub fn run_portfolio_mc(state: State<AppState>, strategy_ids: Vec<i64>) -> Result<serde_json::Value, String> {
    let db = state.db.lock();
    let mut seqs: Vec<Vec<f64>> = Vec::new();
    for id in strategy_ids {
        if let Some(eq) = ops::stored_equity(&db, id) { seqs.push(eq); }
    }
    drop(db);
    // retornos de la equity combinada (la media usa longitud común mínima)
    let combined = ops::mean_equity(&seqs);
    let rets = if combined.len() > 2 { ops::returns_of(&combined) } else {
        // sin equities combinables: alimenta con los retornos disponibles, aplanados
        seqs.iter().flat_map(|s| ops::returns_of(s)).collect::<Vec<f64>>()
    };
    Ok(ops::bootstrap_mc(&rets, 500, 4242))
}

#[tauri::command(async)]
pub fn run_project(state: State<AppState>, steps: Vec<String>) -> Result<serde_json::Value, String> {
    let db = state.db.lock();
    // estrategias más recientes (hasta 8) para los pasos de análisis
    let ids: Vec<i64> = {
        let mut st = db.prepare(
            "select id from strategies order by id desc limit 8").map_err(|e| e.to_string())?;
        let v = st.query_map([], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
        v
    };
    let cfg = EngineCfg::default();
    let mut progressed: Vec<serde_json::Value> = Vec::new();
    let mut failed = false;
    for s in &steps {
        if failed { break }
        let status = match s.as_str() {
            "build" => if ids.is_empty() { Err("sin estrategias generadas todavía".into()) } else { Ok(()) },
            "monte_carlo" => if ids.is_empty() { Err("sin estrategias".into()) } else {
                let mut seqs = Vec::new();
                for id in &ids {
                    if let Some(eq) = ops::stored_equity(&db, *id) { seqs.push(eq); }
                }
                let combined = ops::mean_equity(&seqs);
                let rets = if combined.len() > 2 { ops::returns_of(&combined) } else { seqs.iter().flat_map(|x| ops::returns_of(x)).collect() };
                let _ = ops::bootstrap_mc(&rets, 500, 4242);
                Ok(())
            },
            "spp" => ids.first().ok_or("sin estrategias".to_string()).and_then(|id| {
                let core = load_core(&db, *id)?;
                ops::spp(&core, &cfg).map(|_| ())
            }),
            "optimizer" => ids.first().ok_or("sin estrategias".to_string()).and_then(|id| {
                let core = load_core(&db, *id)?;
                ops::run_grid(&core, &cfg, 5, "wf").map(|_| ())
            }),
            "save" => Ok(()), // el bank ya persiste en SQLite de forma continua
            other => Err(format!("paso desconocido: {other}")),
        };
        match status {
            Ok(()) => progressed.push(serde_json::json!({ "step": s, "status": "done" })),
            Err(e) => {
                progressed.push(serde_json::json!({ "step": s, "status": "error", "note": e }));
                failed = true;
            }
        }
    }
    drop(db);
    Ok(serde_json::json!({ "steps": progressed, "finishedAt": now_ms() }))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64).unwrap_or(0)
}

#[tauri::command(async)]
pub fn get_strategy_chart(state: State<AppState>, strategy_id: i64) -> Result<serde_json::Value, String> {
    let (core, cfg) = {
        let db = state.db.lock();
        let core = load_core(&db, strategy_id)?;
        // la configuracion real del simbolo (pip, contrato, swap, spread por sesion)
        let cfg = cfg_for_symbol(&db, strategy_id);
        (core, cfg)
    };
    let rule = core.effective_rule(&cfg);
    let out = crate::engine::backtest::run_rule(&core.bars, &rule, &cfg).unwrap_or_default();
    // velas reales agregadas, indicadores de la regla, patrones y
    // explicación por operación (engine::chart)
    Ok(crate::engine::chart::build_chart(
        &core.bars, &rule, &out.trades,
        crate::engine::verdicts::oos_fraction(),
    ))
}

fn round2f(v: f64) -> f64 { (v * 10000.0).round() / 10000.0 }

fn export_dataset_file(src: &std::path::Path, destination: &std::path::Path, format: &str) -> Result<i64, String> {
    match format {
        "csv" => {
            use std::io::Write;
            let bars = Qfn::read(src).map_err(|e| e.to_string())?;
            let file = std::fs::File::create(destination).map_err(|e| e.to_string())?;
            let mut writer = std::io::BufWriter::new(file);
            writeln!(writer, "time,open,high,low,close,volume").map_err(|e| e.to_string())?;
            for bar in &bars {
                writeln!(writer, "{},{},{},{},{},{}", bar.time, bar.open, bar.high, bar.low, bar.close, bar.volume)
                    .map_err(|e| e.to_string())?;
            }
            writer.flush().map_err(|e| e.to_string())?;
        }
        "qfd" => {
            std::fs::copy(src, destination).map_err(|e| e.to_string())?;
        }
        _ => return Err(format!("formato de exportación no admitido: {format}")),
    }
    let bytes = std::fs::metadata(destination).map_err(|e| e.to_string())?.len();
    i64::try_from(bytes).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn export_dataset(state: State<AppState>, data_file_id: i64, format: String, destination_path: String) -> Result<serde_json::Value, String> {
    let (path, storage_kind): (String, String) = {
        let db = state.db.lock();
        db.query_row(
            "select df.file_path, df.storage_kind from data_files df where df.id = ?1",
            q![data_file_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional().map_err(|e| e.to_string())?
        .ok_or(format!("dataset {data_file_id} no encontrado"))?
    };
    if storage_kind == "mt5_ticks" {
        return Err("un dataset de ticks no se exporta como velas (csv/qfd)".into());
    }
    let src = std::path::Path::new(&path);
    let destination = std::path::Path::new(&destination_path);
    let bytes = export_dataset_file(src, destination, &format)?;
    let file_name = destination.file_name()
        .and_then(|name| name.to_str())
        .ok_or("la ruta de destino no contiene un nombre de archivo válido")?;
    Ok(serde_json::json!({
        "fileName": file_name,
        "filePath": destination_path,
        "bytes": bytes,
    }))
}

fn save_mq5_file_en(destination: &std::path::Path, code: &str) -> Result<i64, String> {
    if code.trim().is_empty() {
        return Err("no hay código generado que guardar".into());
    }
    let extension_ok = destination
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("mq5"))
        .unwrap_or(false);
    if !extension_ok {
        return Err("el fichero del EA debe terminar en .mq5".into());
    }
    // el contenido guardado es exactamente el EA generado, sin tocar ni un byte
    std::fs::write(destination, code).map_err(|e| e.to_string())?;
    let bytes = std::fs::metadata(destination).map_err(|e| e.to_string())?.len();
    i64::try_from(bytes).map_err(|e| e.to_string())
}

/// Guarda el EA generado en la ruta que el usuario eligió en el diálogo
/// nativo de guardar (botón «Guardar .mq5»): sin copiar/pegar.
#[tauri::command]
pub fn save_mq5_file(destination_path: String, code: String) -> Result<serde_json::Value, String> {
    let destination = std::path::Path::new(&destination_path);
    let bytes = save_mq5_file_en(destination, &code)?;
    let file_name = destination.file_name()
        .and_then(|name| name.to_str())
        .ok_or("la ruta de destino no contiene un nombre de archivo válido")?;
    Ok(serde_json::json!({
        "fileName": file_name,
        "filePath": destination_path,
        "bytes": bytes,
    }))
}

#[tauri::command(async)]
pub fn run_opt_profile(state: State<AppState>, strategy_id: i64) -> Result<serde_json::Value, String> {
    // (el registro del historial se anade al final de la funcion)
    let db = state.db.lock();
    let core = load_core(&db, strategy_id)?;
    let mut v = ops::opt_profile(&core, &EngineCfg::default())?;
    v["strategyId"] = strategy_id.into();
    // historial: la forma del perfil y el mejor parametro
    let shape = v["shape"].as_str().unwrap_or("puntual");
    let verdict = match shape {
        "meseta" => "pass",
        "unimodal" => "warn",
        _ => "fail",
    };
    record_run(
        &db, strategy_id, "opt_profile", verdict,
        &format!("{} · mejor {}", v["param"].as_str().unwrap_or("p1"), v["bestParam"]),
        serde_json::json!({
            "bestParam": v["bestParam"],
            "stableFrom": v["stableFrom"],
            "stableTo": v["stableTo"],
        }),
        serde_json::json!({}),
        &v,
    );
    drop(db);
    Ok(v)
}

// ── tests ─────────────────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_dataset_escribe_el_fichero_seleccionado_y_confirma_su_tamano() {
        let dir = std::env::temp_dir().join(format!("qf_export_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("source.qfn");
        let csv = dir.join("selected.csv");
        let qfd = dir.join("selected.qfd");
        let bars = vec![
            Bar { time: 1_700_000_000, open: 1.1, high: 1.2, low: 1.0, close: 1.15, volume: 100.0 },
            Bar { time: 1_700_000_060, open: 1.15, high: 1.25, low: 1.1, close: 1.2, volume: 120.0 },
        ];
        Qfn::write(&src, &bars).unwrap();

        let csv_bytes = export_dataset_file(&src, &csv, "csv").unwrap();
        let csv_text = std::fs::read_to_string(&csv).unwrap();
        assert!(csv_text.starts_with("time,open,high,low,close,volume\n"));
        assert!(csv_text.contains("1700000000,1.1,1.2,1,1.15,100"));
        assert_eq!(csv_bytes as u64, std::fs::metadata(&csv).unwrap().len());

        let qfd_bytes = export_dataset_file(&src, &qfd, "qfd").unwrap();
        assert_eq!(Qfn::read(&qfd).unwrap().len(), bars.len());
        assert_eq!(qfd_bytes as u64, std::fs::metadata(&qfd).unwrap().len());
        assert!(export_dataset_file(&src, &dir.join("bad.bin"), "bin").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn guardar_mq5_escribe_el_ea_exacto_y_rechaza_lo_demas() {
        let dir = std::env::temp_dir().join(format!("qf_mq5_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let destino = dir.join("Estrategia_GBPUSD_H1_Compra.mq5");
        let codigo = "// EA de prueba\nvoid OnTick() {}\n";
        let bytes = save_mq5_file_en(&destino, codigo).unwrap();
        assert_eq!(std::fs::read_to_string(&destino).unwrap(), codigo);
        assert_eq!(bytes as usize, codigo.len());
        // ni extensión equivocada ni código vacío
        assert!(save_mq5_file_en(&dir.join("ea.txt"), codigo).is_err());
        assert!(save_mq5_file_en(&dir.join("ea.mq5"), "  \n").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn los_flags_wf_usan_trades_duracion_y_drawdown_reales() {
        assert_eq!(wfm_validation_flags(29, 1.0, 20_000.0, 0.0), (true, false));
        assert_eq!(wfm_validation_flags(30, 0.9, 20_000.0, 0.0), (true, false));
        assert_eq!(wfm_validation_flags(30, 1.0, 20_000.0, 16_000.0), (false, false));
        assert_eq!(wfm_validation_flags(30, 1.0, 20_000.0, 16_001.0), (false, true));
    }

    #[test]
    fn drawdown_wf_compara_el_deterioro_oos_con_el_peak_is() {
        let (peak, drawdown) =
            equity_peak_and_max_drawdown([10_000.0, -17_000.0].into_iter(), 10_000.0);
        assert_eq!(peak, 20_000.0);
        assert_eq!(drawdown, 17_000.0);
    }

    #[test]
    fn listar_banco_lee_columnas_existentes_y_devuelve_estrategias() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        conn.execute(
            "insert into symbols (name, asset_class) values ('EURUSD', 'forex')",
            [],
        )
        .unwrap();
        conn.execute(
            "insert into strategies (name, symbol_id, timeframe, origin, logic, robust_score, robust_detail)
             values ('QA strategy', 1, 'm1', 'builder', '{}', 95, '{\"score\":95}')",
            [],
        )
        .unwrap();

        let bank = list_bank_rows(&conn).unwrap();

        assert_eq!(bank.len(), 1);
        assert_eq!(bank[0]["name"], "QA strategy");
        assert_eq!(bank[0]["lastRun"]["oosFrac"], serde_json::Value::Null);
        assert!(bank[0]["robustScore"].is_null(), "el score antiguo no debe presentarse como calificado");

        conn.execute(
            "insert into data_files (id, symbol_id, timeframe, storage_kind, file_path, status)
             values (1, 1, 'm1', 'imported_csv', 'unused.qfn', 'ready')",
            [],
        ).unwrap();
        conn.execute(
            "insert into backtest_runs (strategy_id, data_file_id, engine_cfg)
             values (1, 1, '{}')",
            [],
        ).unwrap();
        conn.execute(
            &format!(
                "update strategies set robust_detail = '{{\"calificado\":true,\"datasetId\":1,\"methodVersion\":{}}}' where id = 1",
                crate::engine::verdicts::ROBUSTNESS_VERSION
            ),
            [],
        ).unwrap();
        let bank = list_bank_rows(&conn).unwrap();
        assert_eq!(bank[0]["robustScore"], 95.0);
    }

    /// Regresión 2026-12-30: las guardadas con robustez estricta salían
    /// «SIN EVIDENCIA» en el Banco porque la generación no escribía las
    /// filas de veredicto. Al leerlas se reconstruyen desde el detalle
    /// calificado, se calcula el holdout y quedan guardadas.
    #[test]
    fn veredicto_de_calificada_sin_filas_se_reconstruye_y_se_guarda() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        conn.execute(
            "insert into symbols (name, asset_class) values ('GBPUSD', 'forex')", [],
        ).unwrap();
        let sym = conn.last_insert_rowid();
        let dir = std::env::temp_dir().join(format!("qf_veredicto_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let qfn = dir.join("gbpusd_h4.qfn");
        let bars: Vec<Bar> = (0..600).map(|i| {
            let base = 1.27 + ((i as f64) * 0.01).sin() * 0.01 + i as f64 * 0.00001;
            Bar { time: 1_700_000_000 + i as i64 * 14_400, open: base,
                  high: base * 1.001, low: base * 0.999, close: base * 1.0004,
                  volume: 1000.0 }
        }).collect();
        Qfn::write(&qfn, &bars).unwrap();
        conn.execute(
            "insert into data_files (symbol_id, timeframe, storage_kind, file_path, status)
             values (?1, 'h4', 'imported_csv', ?2, 'ready')",
            q![sym, qfn.to_string_lossy()],
        ).unwrap();
        let dataset = conn.last_insert_rowid();
        let rule = Rule::new(Direction::Long, vec![
            crate::engine::rule::Condition::PriceVsSma { period: 20 },
        ]).unwrap();
        conn.execute(
            "insert into strategies (name, symbol_id, timeframe, origin, logic, direction)
             values ('Calificada', ?1, 'h4', 'builder', ?2, 'long')",
            q![sym, rule.to_json().to_string()],
        ).unwrap();
        let sid = conn.last_insert_rowid();
        conn.execute(
            "insert into backtest_runs (strategy_id, data_file_id, engine_cfg, mode, status)
             values (?1, ?2, '{}', 'bars', 'done')",
            q![sid, dataset],
        ).unwrap();
        // Detalle tal como quedó en el Windows de Jesús el 2026-12-30:
        // «calificado» con método vigente y dataset, pero sin huella ni
        // procedencia explícita (se generó antes de guardarlas), y con
        // filas pendientes de walk-forward/holdout ya persistidas por un
        // «Calcular evidencias» que no reconoció la procedencia.
        let detail = serde_json::json!({
            "calificado": true, "datasetId": dataset,
            "methodVersion": crate::engine::verdicts::ROBUSTNESS_VERSION,
            "wfe": 72.5, "mcSurvival": 98.0,
            "spp": 100.0, "perfil": 100.0,
        });
        conn.execute(
            "update strategies set robust_detail = ?1 where id = ?2",
            q![detail.to_string(), sid],
        ).unwrap();
        let core = ops::load_strategy(&conn, sid).unwrap().unwrap();
        let fingerprint = crate::engine::verdicts::fingerprint(
            &core, &cfg_for_symbol(&conn, sid), Some(dataset));
        for key in ["walkForward", "holdout"] {
            conn.execute(
                "insert into strategy_verdicts
                   (strategy_id, check_key, estado, detalle, valor, calculado_en, method_version, fingerprint)
                 values (?1, ?2, 'pending', 'sin evidencia suficiente: no consta que los parámetros se buscaran solo en el entrenamiento', null, 1, ?3, ?4)",
                q![sid, key, crate::engine::verdicts::ROBUSTNESS_VERSION, fingerprint],
            ).unwrap();
        }

        let r = get_verdicts_registered(&conn, &[sid]).unwrap();
        let row = &r["rows"][0];
        assert_eq!(row["checks"]["walkForward"]["estado"], "pass", "{row}");
        assert_eq!(row["checks"]["monteCarlo"]["estado"], "pass");
        assert!(row["checks"]["walkForward"]["detalle"].as_str().unwrap()
            .contains("robustez estricta"));
        // Segunda lectura (volver al Banco tras abrir la ficha): el
        // veredicto se lee de lo guardado, sin volver a «SIN EVIDENCIA»
        // ni necesitar «Calcular evidencias».
        let r2 = get_verdicts_registered(&conn, &[sid]).unwrap();
        assert_eq!(r2["rows"][0]["checks"]["walkForward"]["estado"], "pass", "{r2}");
        assert!(!r2["rows"][0]["checks"]["holdout"]["detalle"].as_str().unwrap()
            .contains("no consta"), "el holdout se calcula de verdad: {r2}");
        // La procedencia queda sellada en el detalle con la huella actual.
        let detail_guardado: String = conn.query_row(
            "select robust_detail from strategies where id = ?1",
            q![sid], |r| r.get(0)).unwrap();
        let detail_guardado: serde_json::Value =
            serde_json::from_str(&detail_guardado).unwrap();
        assert_eq!(detail_guardado["fingerprint"], fingerprint);
        assert_eq!(
            detail_guardado["procedencia"]["busquedaSoloEntrenamiento"], true);
        assert_eq!(
            detail_guardado["procedencia"]["validacionYHoldoutNoUsadosParaBuscar"],
            true);

        // Sin calificar: pendiente con el motivo en sencillo, nunca PASS.
        conn.execute(
            "insert into strategies (name, symbol_id, timeframe, origin, logic, direction)
             values ('Sin calificar', ?1, 'h4', 'builder', ?2, 'long')",
            q![sym, rule.to_json().to_string()],
        ).unwrap();
        let sid2 = conn.last_insert_rowid();
        let r = get_verdicts_registered(&conn, &[sid2]).unwrap();
        let row = &r["rows"][0];
        assert_eq!(row["overall"], "pending");
        assert!(row["checks"]["walkForward"]["detalle"].as_str().unwrap()
            .contains("sin superar la robustez estricta"), "{row}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn persistir_progreso_actualiza_las_pasadas_del_build() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        conn.execute(
            "insert into builds (kind, config, status, n_total) values ('builder', '{}', 'running', 1)",
            [],
        )
        .unwrap();
        let build_id = conn.last_insert_rowid();

        persist_build_progress(&conn, build_id, 7, 100).unwrap();

        let progress: (i64, i64) = conn
            .query_row(
                "select n_passed, n_total from builds where id = ?1",
                rusqlite::params![build_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(progress, (7, 100));
    }

    #[test]
    fn finalizar_build_persiste_estado_y_resumen_diagnostico() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        conn.execute(
            "insert into builds (kind, config, status, n_total) values ('builder', '{}', 'running', 10)",
            [],
        )
        .unwrap();
        let build_id = conn.last_insert_rowid();

        finish_build(
            &conn,
            build_id,
            "done",
            0,
            10,
            "No se alcanzó el objetivo.\nFiltro Profit factor >= 1000000000: 480 candidatos descartados.",
        )
        .unwrap();

        let (status, passed, total, summary): (String, i64, i64, Option<String>) = conn.query_row(
            "select status, n_passed, n_total, result_summary from builds where id = ?1",
            rusqlite::params![build_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        ).unwrap();
        assert_eq!(status, "done");
        assert_eq!((passed, total), (0, 10));
        assert!(summary.unwrap().contains("480 candidatos descartados"));
    }

    /// La configuracion del motor sale de los metadatos del simbolo, no de los
    /// valores por defecto (que son de Forex USD-quote).
    #[test]
    fn la_cfg_del_motor_toma_los_datos_del_simbolo() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        conn.execute(
            "insert into symbols (name, asset_class, tick_size, pip_size, commission,
                                  contract_size, swap_long, swap_short,
                                  spread_asia, spread_london, spread_ny)
             values ('USDJPY', 'forex', 0.001, 0.01, 3.5, 100000, 1.2, -0.8, 0.7, 1.0, 1.3)",
            [],
        )
        .unwrap();
        let sym = conn.last_insert_rowid();
        conn.execute(
            "insert into strategies (name, symbol_id, timeframe, origin, logic, params, status)
             values ('S1', ?1, 'm1', 'builder', '{}', '{\"p\":[20,50,0]}', 'active')",
            rusqlite::params![sym],
        )
        .unwrap();
        let sid = conn.last_insert_rowid();

        let cfg = cfg_for_symbol(&conn, sid);
        assert_eq!(cfg.pip_size, 0.01, "el pip debe ser el del simbolo");
        assert_eq!(cfg.tick_size, 0.001);
        assert_eq!(cfg.commission_per_lot, 3.5);
        assert_eq!(cfg.contract_size, 100_000.0);
        assert_eq!(cfg.swap_long, 1.2);
        assert_eq!(cfg.swap_short, -0.8);
        assert_eq!(cfg.spread_asia, Some(0.7));
        assert_eq!(cfg.spread_ny, Some(1.3));
        // y el spread de esa sesion es el del simbolo, no el de por defecto
        let medianoche = 1_699_920_000i64;
        assert_eq!(cfg.spread_pips(medianoche + 9 * 3_600), 1.0);
    }

    /// CSV de mercado en formato simple (time,open,high,low,close,volume).
    fn csv_de_ejemplo(n: usize) -> String {
        let mut s = String::from("time,open,high,low,close,volume\n");
        for i in 0..n {
            let base = 1.1000 + (i as f64) * 0.00001;
            s.push_str(&format!(
                "{},{},{},{},{},100\n",
                1_700_000_000 + (i as i64) * 60,
                base, base * 1.001, base * 0.999, base * 1.0005
            ));
        }
        s
    }

    /// Importar un CSV de verdad: lee, limpia, guarda el QFN y registra el dataset.
    #[test]
    fn importar_csv_registra_el_dataset_y_guarda_el_qfn() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        conn.execute(
            "insert into symbols (name, asset_class) values ('EURUSD', 'forex')",
            [],
        )
        .unwrap();
        let sym = conn.last_insert_rowid();

        let dir = std::env::temp_dir().join(format!("qf_import_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let csv = dir.join("eurusd.csv");
        std::fs::write(&csv, csv_de_ejemplo(500)).unwrap();

        let (row, calidad) = import_csv_registered(&conn, &dir, sym, None, &csv)
            .expect("la importacion debe funcionar y detectar la temporalidad");

        assert_eq!(row.symbol_id, sym);
        assert_eq!(row.timeframe, "m1");
        assert_eq!(row.storage_kind, "imported_csv");
        assert_eq!(row.n_bars, 500, "debe registrar todas las barras");
        assert_eq!(row.status, "ready");
        // el diagnostico dice que el fichero esta limpio
        assert_eq!(calidad["limpio"], true);
        assert_eq!(calidad["nBars"], 500);
        assert_eq!(calidad["timeframe"], "m1", "temporalidad detectada del fichero");

        // el QFN queda escrito en disco
        let qfn = dir.join("eurusd_m1.qfn");
        assert!(qfn.exists(), "falta el fichero QFN");
        let bars = crate::engine::datastore::Qfn::read(&qfn).unwrap();
        assert_eq!(bars.len(), 500);
        // el tamaño devuelto es el real de la copia local, no 0 («0,0 MB»)
        assert_eq!(row.compressed_bytes,
            std::fs::metadata(&qfn).unwrap().len() as i64);
        assert!(row.compressed_bytes > 0);

        // y el dataset esta en la base de datos
        let (n, kind): (i64, String) = conn
            .query_row(
                "select count(*), max(storage_kind) from data_files where symbol_id = ?1",
                q![sym],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(n, 1);
        assert_eq!(kind, "imported_csv");

        let _ = std::fs::remove_dir_all(&dir);
    }


    /// El diagnostico de calidad detecta huecos, volumen cero y precios imposibles.
    #[test]
    fn el_diagnostico_avisa_de_huecos_y_precios_incoherentes() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        conn.execute(
            "insert into symbols (name, asset_class) values ('EURUSD', 'forex')",
            [],
        )
        .unwrap();
        let sym = conn.last_insert_rowid();

        let dir = std::env::temp_dir().join(format!("qf_calidad_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let csv = dir.join("roto.csv");
        // 210 filas, un hueco de una barra, un volumen cero y un close imposible
        let mut s = String::from("time,open,high,low,close,volume\n");
        for i in 0..210i64 {
            if i == 120 { continue; }
            let t = 1_700_000_000 + i * 60;
            if i == 50 {
                // precio imposible: se descarta
                s.push_str(&format!("{t},1.1,1.2,1.0,9.9,100\n"));
            } else if i == 60 {
                // sin volumen: se acepta pero se avisa
                s.push_str(&format!("{t},1.1,1.2,1.0,1.15,0\n"));
            } else {
                s.push_str(&format!("{t},1.1,1.2,1.0,1.15,100\n"));
            }
        }
        std::fs::write(&csv, s).unwrap();

        let (row, calidad) = import_csv_registered(&conn, &dir, sym, None, &csv).unwrap();
        // 210 filas: se descarta la de precio imposible (209) y falta una por el hueco (208)
        assert_eq!(row.n_bars, 208);
        // el hueco se detecta comparando el paso esperado
        assert_eq!(calidad["limpio"], false);
        // la fila imposible se descarta y se avisa
        assert!(calidad["skipped"].as_i64().unwrap() >= 1, "filas descartadas: {calidad}");
        // el hueco se detecta
        assert!(calidad["huecos"].as_i64().unwrap() >= 1, "huecos: {calidad}");
        // y el volumen cero se avisa
        assert!(calidad["sinVolumen"].as_i64().unwrap() >= 1);
        let avisos = calidad["avisos"].as_array().unwrap();
        assert!(avisos.len() >= 2, "avisos: {avisos:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Un CSV que no existe debe fallar con mensaje claro (no inventarse datos).
    #[test]
    fn importar_un_fichero_inexistente_falla() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        let dir = std::env::temp_dir().join(format!("qf_import_mal_{}", std::process::id()));
        let err = import_csv_registered(
            &conn, &dir, 1, None,
            std::path::Path::new("no_existe_este_fichero.csv"),
        );
        assert!(err.is_err(), "debe fallar si el fichero no existe");
    }

    /// Importar ticks MT5: guarda el .sqt local, registra el dataset con su
    /// informe y el almacenamiento se puede releer tick a tick.
    #[test]
    fn importar_ticks_mt5_registra_el_dataset_y_guarda_el_sqt() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        conn.execute(
            "insert into symbols (name, asset_class) values ('GBPUSD', 'forex')",
            [],
        )
        .unwrap();
        let sym = conn.last_insert_rowid();

        let dir = std::env::temp_dir().join(format!("qf_ticks_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let csv = dir.join("GBPUSD_ticks.csv");
        // Export MT5 sintético: TSV, CRLF y bid/ask en blanco según el tick.
        std::fs::write(
            &csv,
            "<DATE>\t<TIME>\t<BID>\t<ASK>\t<LAST>\t<VOLUME>\t<FLAGS>\r\n\
             2026.01.02\t00:01:00.933\t1.34640\t1.34731\t\t\t6\r\n\
             2026.01.02\t00:01:01.100\t\t1.34720\t\t\t4\r\n\
             2026.01.02\t00:01:02.500\t1.34655\t\t\t\t2\r\n",
        )
        .unwrap();

        let (row, calidad) = import_ticks_registered(&conn, &dir, sym, &csv)
            .expect("la importación de ticks debe funcionar");
        assert_eq!(row.timeframe, "tick");
        assert_eq!(row.storage_kind, "mt5_ticks");
        assert_eq!(row.n_ticks, 3);
        assert_eq!(row.n_bars, 0);
        assert_eq!(row.source_name.as_deref(), Some("GBPUSD_ticks.csv"));
        assert_eq!(calidad["ticks"], 3);
        assert_eq!(calidad["avisos"][0], "sin avisos: el fichero es limpio");

        // El .sqt local existe, el original sigue intacto y no queda parcial.
        let sqt = dir.join("GBPUSD_ticks_tick.sqt");
        assert!(sqt.exists(), "falta el fichero .sqt");
        assert!(!dir.join("GBPUSD_ticks_tick.sqt.partial").exists());
        assert!(csv.exists());
        let mut leidos = Vec::new();
        let meta = crate::engine::ticks::read_tick_store_file(&sqt, &mut |t| leidos.push(*t))
            .unwrap();
        assert_eq!(meta.ticks, 3);
        assert_eq!(leidos[1].bid, 1.34640, "bid arrastrado");
        assert_eq!(leidos[2].ask, 1.34720, "ask arrastrado");

        // Registrado en DB con informe de calidad guardado.
        let (kind, n_ticks, informe): (String, i64, String) = conn
            .query_row(
                "select storage_kind, n_ticks, quality_report from data_files where id = ?1",
                q![row.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(kind, "mt5_ticks");
        assert_eq!(n_ticks, 3);
        assert!(informe.contains("\"ticks\":3"), "{informe}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Un fichero de velas no es de ticks: error claro, sin dataset ni
    /// fichero parcial a medias.
    #[test]
    fn importar_velas_como_ticks_falla_sin_dejar_dataset() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        conn.execute(
            "insert into symbols (name, asset_class) values ('GBPUSD', 'forex')",
            [],
        )
        .unwrap();
        let sym = conn.last_insert_rowid();

        let dir = std::env::temp_dir().join(format!("qf_ticks_mal_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let csv = dir.join("GBPUSD_H1.csv");
        std::fs::write(
            &csv,
            "<DATE>\t<TIME>\t<OPEN>\t<HIGH>\t<LOW>\t<CLOSE>\t<TICKVOL>\t<VOL>\t<SPREAD>\n\
             2026.01.02\t00:00:00\t1.34640\t1.34700\t1.34600\t1.34680\t1234\t0\t8\n",
        )
        .unwrap();

        let err = import_ticks_registered(&conn, &dir, sym, &csv).unwrap_err();
        assert!(err.contains("no parece un fichero de ticks de MT5"), "{err}");
        let n: i64 = conn
            .query_row("select count(*) from data_files", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "no debe quedar dataset a medias");
        assert!(!dir.join("GBPUSD_H1_tick.sqt").exists());
        assert!(!dir.join("GBPUSD_H1_tick.sqt.partial").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// H4: probar una estrategia sobre los ticks importados registra la
    /// corrida con mode='ticks', devuelve métricas y comparación con
    /// barras, y el banco sigue mostrando la última corrida en barras.
    #[test]
    fn backtest_sobre_ticks_registra_corrida_y_compara_con_barras() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        conn.execute(
            "insert into symbols (name, asset_class) values ('GBPUSD', 'forex')",
            [],
        )
        .unwrap();
        let sym = conn.last_insert_rowid();
        seed_templates(&conn).unwrap();

        // ticks sintéticos m1: plano, ruptura al alza en la vela 10 y caída
        // con hueco en la 31 que toca el stop
        let dir = std::env::temp_dir().join(format!("qf_tick_bt_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let csv = dir.join("GBPUSD_ticks.csv");
        let mut texto = String::from("<DATE>\t<TIME>\t<BID>\t<ASK>\t<LAST>\t<VOLUME>\t<FLAGS>\r\n");
        for i in 0..80 {
            let bid = if i < 10 {
                1.1000
            } else if i == 10 {
                1.1010
            } else if i < 31 {
                1.1012
            } else {
                1.0970
            };
            texto.push_str(&format!(
                "2026.01.02\t{:02}:{:02}:00.000\t{:.5}\t{:.5}\t\t\t6\r\n",
                i / 60,
                i % 60,
                bid,
                bid + 0.0002
            ));
        }
        std::fs::write(&csv, texto).unwrap();
        import_ticks_registered(&conn, &dir, sym, &csv).unwrap();

        conn.execute(
            "insert into strategies (name, symbol_id, timeframe, template_id, origin, logic, params, direction)
             values ('Ruptura ticks', ?1, 'm1', 3, 'builder', '{}', '{\"p\":[5,2,3]}', 'long')",
            q![sym],
        )
        .unwrap();
        let sid = conn.last_insert_rowid();

        // corrida en barras previa: el banco debe seguir enseñando esta
        conn.execute(
            "insert into data_files (symbol_id, timeframe, storage_kind, file_path, status)
             values (?1, 'm1', 'imported_csv', 'x.qfn', 'ready')",
            q![sym],
        )
        .unwrap();
        let bar_dataset = conn.last_insert_rowid();
        conn.execute(
            "insert into backtest_runs (strategy_id, data_file_id, engine_cfg, net_profit, status)
             values (?1, ?2, '{}', 123.0, 'done')",
            q![sid, bar_dataset],
        )
        .unwrap();

        let r = run_tick_backtest_registered(&conn, sid).expect("corrida sobre ticks");
        assert_eq!(r["mode"], "ticks");
        assert_eq!(r["nTicks"], 80);
        assert_eq!(r["metrics"]["nTrades"], 1);
        assert_eq!(r["trades"][0]["exitReason"], "stop_loss");
        assert!(r["comparacion"]["texto"].as_str().unwrap().contains("Sobre ticks"));

        let (mode, net): (String, f64) = conn
            .query_row(
                "select mode, net_profit from backtest_runs where id = ?1",
                q![r["runId"].as_i64().unwrap()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(mode, "ticks");
        assert!(net < 0.0, "el hueco contra el stop pierde: {net}");

        // el banco no mezcla: sigue con la corrida en barras (123)
        let banco = list_bank_rows(&conn).unwrap();
        assert_eq!(banco[0]["netProfit"], 123.0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Sin ticks importados para el símbolo, error claro y sin corrida.
    #[test]
    fn backtest_sobre_ticks_sin_dataset_falla_claro() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        conn.execute(
            "insert into symbols (name, asset_class) values ('EURUSD', 'forex')",
            [],
        )
        .unwrap();
        let sym = conn.last_insert_rowid();
        seed_templates(&conn).unwrap();
        conn.execute(
            "insert into strategies (name, symbol_id, timeframe, template_id, origin, logic, params)
             values ('Sin ticks', ?1, 'h1', 1, 'builder', '{}', '{\"p\":[5,20,0]}')",
            q![sym],
        )
        .unwrap();
        let sid = conn.last_insert_rowid();
        let err = run_tick_backtest_registered(&conn, sid).unwrap_err();
        assert!(err.contains("no hay ticks importados para EURUSD"), "{err}");
        let n: i64 = conn
            .query_row("select count(*) from backtest_runs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }
    /// Eliminar datos: borra fila y copia local, nunca el original; con
    /// corridas dependientes bloquea con el motivo.
    #[test]
    fn eliminar_dataset_borra_copia_local_y_bloquea_con_corridas() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        conn.execute(
            "insert into symbols (name, asset_class) values ('GBPUSD', 'forex')", [],
        ).unwrap();
        let sym = conn.last_insert_rowid();
        let dir = std::env::temp_dir().join(format!("qf_borrar_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let copia = dir.join("gbpusd_tick.sqt");
        std::fs::write(&copia, b"copia local").unwrap();
        conn.execute(
            "insert into data_files (symbol_id, timeframe, storage_kind, file_path, status)
             values (?1, 'tick', 'mt5_ticks', ?2, 'ready')",
            q![sym, copia.to_string_lossy()],
        ).unwrap();
        let dataset = conn.last_insert_rowid();

        // con una corrida dependiente, bloquea y no borra nada
        conn.execute(
            "insert into strategies (name, symbol_id, timeframe, origin, logic)
             values ('S', ?1, 'h1', 'builder', '{}')", q![sym],
        ).unwrap();
        let sid = conn.last_insert_rowid();
        conn.execute(
            "insert into backtest_runs (strategy_id, data_file_id, engine_cfg)
             values (?1, ?2, '{}')", q![sid, dataset],
        ).unwrap();
        let err = delete_data_file_registered(&conn, &dir, dataset).unwrap_err();
        assert!(err.contains("no se puede eliminar"), "{err}");
        assert!(copia.exists(), "bloqueado: la copia sigue");

        // sin corridas, borra fila y copia local
        conn.execute("delete from backtest_runs", []).unwrap();
        let r = delete_data_file_registered(&conn, &dir, dataset).unwrap();
        assert_eq!(r["copiaLocalBorrada"], true);
        assert!(!copia.exists(), "la copia local se borra");
        let n: i64 = conn.query_row("select count(*) from data_files", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);

        // una ruta fuera del directorio de la app (el original) no se toca
        let original = std::env::temp_dir().join(format!("qf_original_{}.csv", std::process::id()));
        std::fs::write(&original, b"original del usuario").unwrap();
        conn.execute(
            "insert into data_files (symbol_id, timeframe, storage_kind, file_path, status)
             values (?1, 'h1', 'imported_csv', ?2, 'ready')",
            q![sym, original.to_string_lossy()],
        ).unwrap();
        let dataset2 = conn.last_insert_rowid();
        let r = delete_data_file_registered(&conn, &dir, dataset2).unwrap();
        assert_eq!(r["copiaLocalBorrada"], false);
        assert!(original.exists(), "el original del usuario no se toca");
        let _ = std::fs::remove_file(&original);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Eliminar una estrategia borra en transacción todo lo que depende
    /// de ella y nada más: ni los datos importados ni otras estrategias.
    #[test]
    fn eliminar_estrategia_borra_dependencias_y_respeta_el_resto() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        conn.execute_batch(crate::engine::analysis::SCHEMA).unwrap();
        conn.execute(
            "insert into symbols (name, asset_class) values ('GBPUSD', 'forex')", [],
        ).unwrap();
        let sym = conn.last_insert_rowid();
        conn.execute(
            "insert into data_files (symbol_id, timeframe, storage_kind, file_path, status)
             values (?1, 'h1', 'imported_csv', 'gbpusd.qfn', 'ready')", q![sym],
        ).unwrap();
        let dataset = conn.last_insert_rowid();
        let mk = |nombre: &str| {
            conn.execute(
                "insert into strategies (name, symbol_id, timeframe, origin, logic)
                 values (?1, ?2, 'h1', 'builder', '{}')", q![nombre, sym],
            ).unwrap();
            conn.last_insert_rowid()
        };
        let sid = mk("Para borrar");
        let otra = mk("Se queda");
        for id in [sid, otra] {
            conn.execute(
                "insert into backtest_runs (strategy_id, data_file_id, engine_cfg)
                 values (?1, ?2, '{}')", q![id, dataset],
            ).unwrap();
            conn.execute(
                "insert into strategy_verdicts (strategy_id, check_key, estado)
                 values (?1, 'spp', 'pass')", q![id],
            ).unwrap();
            conn.execute(
                "insert into analysis_runs (strategy_id, kind) values (?1, 'retest')",
                q![id],
            ).unwrap();
            conn.execute(
                "insert into exports (strategy_id, platform) values (?1, 'mql5')",
                q![id],
            ).unwrap();
            conn.execute(
                "insert into custom_analyses (strategy_id, script) values (?1, 'x.py')",
                q![id],
            ).unwrap();
        }
        conn.execute(
            "insert into portfolio_runs (model, strategy_ids, weights, metrics)
             values ('equal_weight', ?1, '[0.5,0.5]', '{}')",
            q![format!("[{sid},{otra}]")],
        ).unwrap();
        conn.execute(
            "insert into portfolio_runs (model, strategy_ids, weights, metrics)
             values ('equal_weight', ?1, '[1.0]', '{}')",
            q![format!("[{otra}]")],
        ).unwrap();

        let r = delete_strategy_registered(&conn, sid).unwrap();
        assert_eq!(r["nombre"], "Para borrar");
        assert_eq!(r["borrado"]["corridas"], 1);
        assert_eq!(r["borrado"]["carteras"], 1);

        let cuenta = |sql: &str| -> i64 {
            conn.query_row(sql, [], |row| row.get(0)).unwrap()
        };
        assert_eq!(cuenta("select count(*) from strategies"), 1);
        assert_eq!(cuenta("select count(*) from backtest_runs"), 1);
        assert_eq!(cuenta("select count(*) from strategy_verdicts"), 1);
        assert_eq!(cuenta("select count(*) from analysis_runs"), 1);
        assert_eq!(cuenta("select count(*) from exports"), 1);
        assert_eq!(cuenta("select count(*) from custom_analyses"), 1);
        assert_eq!(cuenta("select count(*) from portfolio_runs"), 1);
        assert_eq!(cuenta("select count(*) from data_files"), 1);
        let queda: i64 = conn
            .query_row("select id from strategies", [], |row| row.get(0)).unwrap();
        assert_eq!(queda, otra);

        // Inexistente: error legible y sin tocar nada.
        let err = delete_strategy_registered(&conn, sid).unwrap_err();
        assert!(err.contains("ya no existe"), "{err}");
        assert_eq!(cuenta("select count(*) from strategies"), 1);
    }

    /// Eliminar varias estrategias de una vez: una sola transacción, o
    /// todas o ninguna; los datos importados no se tocan.
    #[test]
    fn eliminar_varias_estrategias_es_todo_o_nada() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        conn.execute(
            "insert into symbols (name, asset_class) values ('GBPUSD', 'forex')", [],
        ).unwrap();
        let sym = conn.last_insert_rowid();
        conn.execute(
            "insert into data_files (symbol_id, timeframe, storage_kind, file_path, status)
             values (?1, 'h4', 'imported_csv', 'gbpusd.qfn', 'ready')", q![sym],
        ).unwrap();
        let dataset = conn.last_insert_rowid();
        let mk = |nombre: &str| {
            conn.execute(
                "insert into strategies (name, symbol_id, timeframe, origin, logic)
                 values (?1, ?2, 'h4', 'builder', '{}')", q![nombre, sym],
            ).unwrap();
            let id = conn.last_insert_rowid();
            conn.execute(
                "insert into backtest_runs (strategy_id, data_file_id, engine_cfg)
                 values (?1, ?2, '{}')", q![id, dataset],
            ).unwrap();
            id
        };
        let a = mk("A");
        let b = mk("B");
        let c = mk("Se queda");
        let cuenta = |sql: &str| -> i64 {
            conn.query_row(sql, [], |row| row.get(0)).unwrap()
        };

        // Con una inexistente en la selección no se borra ninguna.
        let err = delete_strategies_registered(&conn, &[a, 999_999]).unwrap_err();
        assert!(err.contains("ninguna"), "{err}");
        assert_eq!(cuenta("select count(*) from strategies"), 3);

        // Selección vacía: error legible.
        assert!(delete_strategies_registered(&conn, &[]).is_err());

        // Duplicados en la selección cuentan una vez.
        let r = delete_strategies_registered(&conn, &[a, b, a]).unwrap();
        assert_eq!(r["eliminadas"], 2);
        assert_eq!(cuenta("select count(*) from strategies"), 1);
        assert_eq!(cuenta("select count(*) from backtest_runs"), 1);
        assert_eq!(cuenta("select count(*) from data_files"), 1);
        let queda: i64 = conn
            .query_row("select id from strategies", [], |row| row.get(0)).unwrap();
        assert_eq!(queda, c);
    }

    /// El progreso de importación de ticks avisa con bytes y ticks, y
    /// termina en el total del fichero.
    #[test]
    fn importar_ticks_avisa_del_progreso() {
        let dir = std::env::temp_dir().join(format!("qf_progreso_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let csv = dir.join("ticks.csv");
        let mut texto = String::from("<DATE>\t<TIME>\t<BID>\t<ASK>\t<LAST>\t<VOLUME>\t<FLAGS>\n");
        for i in 0..120_000i64 {
            let seg = i % 86_400;
            texto.push_str(&format!(
                "2026.01.02\t{:02}:{:02}:{:02}.000\t1.27000\t1.27008\t\t\t6\n",
                seg / 3600, (seg / 60) % 60, seg % 60));
        }
        std::fs::write(&csv, &texto).unwrap();
        let total = texto.len() as u64;
        let mut avisos: Vec<(u64, u64, u64)> = Vec::new();
        let (_dest, _bytes, _nombre, report) = write_ticks_store(
            &dir, &csv, &mut |leidos, total_aviso, ticks| {
                avisos.push((leidos, total_aviso, ticks));
            }).unwrap();
        assert_eq!(report.ticks, 120_000);
        assert!(avisos.len() >= 3, "avisos de progreso: {avisos:?}");
        assert_eq!(avisos.first().unwrap().0, 0);
        let ultimo = avisos.last().unwrap();
        assert_eq!(ultimo.0, total, "termina en el total de bytes");
        assert_eq!(ultimo.1, total);
        assert_eq!(ultimo.2, 120_000);
        assert!(avisos.windows(2).all(|par| par[1].0 >= par[0].0), "bytes crecientes");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
