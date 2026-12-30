//! Registro demo automático desde MT5 (H8, 2026-12-30).
//!
//! Todos los EA exportados escriben solos, sin registro manual, en el
//! mismo CSV común `MQL5/Files/SophieQuant/demo.csv`, cada línea con su
//! magic, símbolo y timeframe. SophieQuant importa ese único fichero
//! (descargado del VPS donde corre MT5), filtra por magic, deduplica por
//! (magic, ticket de deal, evento) para poder reimportarlo cada semana
//! sin duplicar, y resume por estrategia. Los antiguos
//! `demo_<magic>.csv` tienen el mismo formato y se siguen importando.
//! No se guarda ningún dato de cuenta.

use rusqlite::{params, Connection};

pub const SCHEMA: &str = "
create table if not exists demo_events (
  id integer primary key,
  magic integer not null,
  evento text not null,
  epoch integer not null default 0,
  simbolo text not null default '',
  timeframe text not null default '',
  deal_ticket integer not null default 0,
  position_ticket integer not null default 0,
  direccion text not null default '',
  lotes real not null default 0,
  precio real not null default 0,
  beneficio real not null default 0,
  swap real not null default 0,
  comision real not null default 0,
  motivo text not null default '',
  comentario text not null default '',
  importado_en integer not null default (unixepoch()),
  unique (magic, deal_ticket, evento, epoch, comentario)
);
";

#[derive(Debug, Clone, PartialEq)]
pub struct DemoEvent {
    pub evento: String,
    pub epoch: i64,
    pub magic: i64,
    pub simbolo: String,
    pub timeframe: String,
    pub deal_ticket: i64,
    pub position_ticket: i64,
    pub direccion: String,
    pub lotes: f64,
    pub precio: f64,
    pub beneficio: f64,
    pub swap: f64,
    pub comision: f64,
    pub motivo: String,
    pub comentario: String,
}

/// Parsea el CSV que escribe el EA. Separador «;» y decimales con punto,
/// tal como lo escribe MQL5 con FILE_CSV. Las líneas que no cuadran se
/// cuentan como descartadas y se dicen, no se inventan.
pub fn parse_demo_log(texto: &str) -> Result<(Vec<DemoEvent>, usize), String> {
    let mut eventos = Vec::new();
    let mut descartadas = 0usize;
    for linea in texto.lines() {
        let linea = linea.trim().trim_start_matches('\u{feff}');
        if linea.is_empty() {
            continue;
        }
        // Cabecera: puede repetirse si dos EA arrancan a la vez sobre el
        // fichero común vacío; se salta siempre, no cuenta como descartada.
        if linea.to_lowercase().starts_with("version;evento") {
            continue;
        }
        let c: Vec<&str> = linea.split(';').collect();
        if c.len() < 16 {
            descartadas += 1;
            continue;
        }
        let num = |i: usize| c[i].trim().replace(',', ".").parse::<f64>().unwrap_or(0.0);
        let entero = |i: usize| c[i].trim().parse::<i64>().unwrap_or(0);
        let evento = c[1].trim().to_lowercase();
        if !matches!(evento.as_str(), "inicio" | "apertura" | "cierre" | "rechazo" | "aviso") {
            descartadas += 1;
            continue;
        }
        eventos.push(DemoEvent {
            evento,
            epoch: entero(2),
            magic: entero(3),
            simbolo: c[4].trim().to_string(),
            timeframe: c[5].trim().to_string(),
            deal_ticket: entero(6),
            position_ticket: entero(7),
            direccion: c[8].trim().to_lowercase(),
            lotes: num(9),
            precio: num(10),
            beneficio: num(11),
            swap: num(12),
            comision: num(13),
            motivo: c[14].trim().to_string(),
            comentario: c[15..].join(";").trim().to_string(),
        });
    }
    if eventos.is_empty() && descartadas == 0 {
        return Err(
            "el fichero está vacío: el EA escribe el registro al arrancar y con cada operación. \
             Comprueba que elegiste el demo.csv común de MQL5/Files/SophieQuant (o un demo_<magic>.csv antiguo)."
                .into(),
        );
    }
    if eventos.is_empty() {
        return Err(format!(
            "no se reconoció ninguna línea del registro ({descartadas} descartadas). \
             Debe ser el demo.csv común que escriben los EA de SophieQuant en MQL5/Files/SophieQuant (o un demo_<magic>.csv antiguo)."
        ));
    }
    Ok((eventos, descartadas))
}

/// Importa eventos deduplicando: reimportar el mismo fichero cada semana
/// solo añade lo nuevo.
pub fn import_demo_events(
    db: &Connection,
    eventos: &[DemoEvent],
) -> Result<(usize, usize), String> {
    db.execute_batch(SCHEMA).map_err(|e| e.to_string())?;
    let mut nuevos = 0usize;
    for e in eventos {
        let n = db
            .execute(
                "insert or ignore into demo_events
                 (magic, evento, epoch, simbolo, timeframe, deal_ticket,
                  position_ticket, direccion, lotes, precio, beneficio,
                  swap, comision, motivo, comentario)
                 values (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
                params![
                    e.magic, e.evento, e.epoch, e.simbolo, e.timeframe,
                    e.deal_ticket, e.position_ticket, e.direccion, e.lotes,
                    e.precio, e.beneficio, e.swap, e.comision, e.motivo,
                    e.comentario
                ],
            )
            .map_err(|err| err.to_string())?;
        nuevos += n;
    }
    Ok((nuevos, eventos.len() - nuevos))
}

/// Resumen por estrategia (magic = 910000000 + id) con lo esperado del
/// backtest en barras para comparar sin prometer nada. El drawdown es el
/// de la curva de beneficio cerrado acumulado, en dinero: honesto con lo
/// que el registro sabe; no ve el flotante intra-operación.
pub fn demo_summary(db: &Connection) -> Result<Vec<serde_json::Value>, String> {
    db.execute_batch(SCHEMA).map_err(|e| e.to_string())?;
    let mut st = db
        .prepare(
            "select magic, evento, epoch, simbolo, timeframe, direccion,
                    beneficio, swap, comision, motivo, comentario
             from demo_events order by magic, epoch, id",
        )
        .map_err(|e| e.to_string())?;
    let filas: Vec<(i64, String, i64, String, String, String, f64, f64, f64, String, String)> = st
        .query_map([], |r| {
            Ok((
                r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?,
                r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?,
                r.get(10)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    drop(st);

    let mut por_magic: std::collections::BTreeMap<i64, Vec<_>> = Default::default();
    for f in filas {
        por_magic.entry(f.0).or_default().push(f);
    }

    let mut salida = Vec::new();
    for (magic, eventos) in por_magic {
        let strategy_id = magic - 910_000_000;
        let nombre: Option<String> = db
            .query_row(
                "select name from strategies where id = ?1",
                params![strategy_id],
                |r| r.get(0),
            )
            .ok();
        let esperado: Option<(f64, i64, f64)> = db
            .query_row(
                "select net_profit, n_trades, max_dd from backtest_runs
                 where strategy_id = ?1 and mode = 'bars'
                 order by id desc limit 1",
                params![strategy_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok();

        let mut aperturas = 0i64;
        let mut cerradas = 0i64;
        let mut ganadoras = 0i64;
        let mut neto = 0.0f64;
        let mut acumulado = 0.0f64;
        let mut pico = 0.0f64;
        let mut dd_cerrado = 0.0f64;
        let mut rechazos = 0i64;
        let mut avisos: Vec<String> = Vec::new();
        let mut ultima_epoch = 0i64;
        let mut simbolo = String::new();
        let mut timeframe = String::new();
        for (_, evento, epoch, sim, tf, _dir, beneficio, swap, comision, motivo, comentario) in &eventos {
            ultima_epoch = ultima_epoch.max(*epoch);
            if !sim.is_empty() { simbolo = sim.clone(); }
            if !tf.is_empty() { timeframe = tf.clone(); }
            match evento.as_str() {
                "apertura" => aperturas += 1,
                "cierre" => {
                    cerradas += 1;
                    let resultado = beneficio + swap + comision;
                    neto += resultado;
                    if resultado > 0.0 { ganadoras += 1; }
                    acumulado += resultado;
                    pico = pico.max(acumulado);
                    dd_cerrado = dd_cerrado.max(pico - acumulado);
                }
                "rechazo" => {
                    rechazos += 1;
                    if avisos.len() < 5 {
                        avisos.push(format!("Rechazo: {motivo} {comentario}").trim().to_string());
                    }
                }
                "aviso" => {
                    if avisos.len() < 5 {
                        avisos.push(format!("{motivo} {comentario}").trim().to_string());
                    }
                }
                _ => {}
            }
        }
        salida.push(serde_json::json!({
            "magic": magic,
            "strategyId": if nombre.is_some() { Some(strategy_id) } else { None },
            "nombre": nombre.unwrap_or_else(|| format!("EA con magic {magic} (sin estrategia en el Banco)")),
            "simbolo": simbolo,
            "timeframe": timeframe,
            "aperturas": aperturas,
            "cerradas": cerradas,
            "abiertas": (aperturas - cerradas).max(0),
            "ganadoras": ganadoras,
            "beneficioNeto": (neto * 100.0).round() / 100.0,
            "drawdownCerrado": (dd_cerrado * 100.0).round() / 100.0,
            "rechazos": rechazos,
            "avisos": avisos,
            "ultimaEpoch": ultima_epoch,
            "esperado": esperado.map(|(net, trades, dd)| serde_json::json!({
                "beneficioNetoBacktest": net,
                "operacionesBacktest": trades,
                "maxDdBacktest": dd,
                "beneficioPorOperacion": if trades > 0 {
                    serde_json::json!((net / trades as f64 * 100.0).round() / 100.0)
                } else { serde_json::Value::Null },
            })),
        }));
    }
    Ok(salida)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = "version;evento;epoch;magic;simbolo;timeframe;deal;posicion;direccion;lotes;precio;beneficio;swap;comision;motivo;comentario\n\
        1;inicio;1767225600;910000114;GBPUSD;H4;0;0;;0;0;0;0;0;arranque;huella abc\n\
        1;apertura;1767312000;910000114;GBPUSD;H4;1001;501;venta;0.10;1.27000;0;0;0;experto;\n\
        1;cierre;1767398400;910000114;GBPUSD;H4;1002;501;compra;0.10;1.26000;100.00;-1.50;0;objetivo;\n\
        1;apertura;1767484800;910000114;GBPUSD;H4;1003;502;venta;0.10;1.26500;0;0;0;experto;\n\
        1;cierre;1767571200;910000114;GBPUSD;H4;1004;502;compra;0.10;1.27500;-100.00;0;0;stop;\n\
        1;rechazo;1767657600;910000114;GBPUSD;H4;0;0;venta;0.10;0;0;0;0;10018;mercado cerrado\n\
        linea rota\n";

    #[test]
    fn parsea_el_registro_del_ea_y_cuenta_descartadas() {
        let (eventos, descartadas) = parse_demo_log(FIXTURE).unwrap();
        assert_eq!(eventos.len(), 6);
        assert_eq!(descartadas, 1);
        assert_eq!(eventos[2].beneficio, 100.0);
        assert_eq!(eventos[2].swap, -1.5);
    }

    #[test]
    fn importar_dos_veces_no_duplica_y_resume_por_estrategia() {
        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        conn.execute(
            "insert into symbols (name, asset_class) values ('GBPUSD', 'forex')", [],
        ).unwrap();
        let sym = conn.last_insert_rowid();
        conn.execute(
            "insert into strategies (id, name, symbol_id, timeframe, origin, logic)
             values (114, 'Volatilidad + MACD venta', ?1, 'h4', 'builder', '{}')",
            params![sym],
        ).unwrap();
        conn.execute(
            "insert into data_files (symbol_id, timeframe, storage_kind, file_path, status)
             values (?1, 'h4', 'imported_csv', 'gbpusd.qfn', 'ready')",
            params![sym],
        ).unwrap();
        let dataset = conn.last_insert_rowid();
        conn.execute(
            "insert into backtest_runs (strategy_id, data_file_id, engine_cfg, net_profit, n_trades, max_dd, mode)
             values (114, ?1, '{}', 1823.0, 173, 6.8, 'bars')",
            params![dataset],
        ).unwrap();

        let (eventos, _) = parse_demo_log(FIXTURE).unwrap();
        assert_eq!(import_demo_events(&conn, &eventos).unwrap(), (6, 0));
        assert_eq!(import_demo_events(&conn, &eventos).unwrap(), (0, 6));

        let resumen = demo_summary(&conn).unwrap();
        assert_eq!(resumen.len(), 1);
        let r = &resumen[0];
        assert_eq!(r["nombre"], "Volatilidad + MACD venta");
        assert_eq!(r["cerradas"], 2);
        assert_eq!(r["ganadoras"], 1);
        assert_eq!(r["beneficioNeto"], -1.5);
        assert_eq!(r["drawdownCerrado"], 100.0);
        assert_eq!(r["rechazos"], 1);
        assert_eq!(r["esperado"]["operacionesBacktest"], 173);
    }

    #[test]
    fn fichero_comun_filtra_por_magic_y_no_duplica() {
        // Un solo demo.csv con dos estrategias entrelazadas y cabecera
        // repetida, como si dos EA arrancaran a la vez en el VPS.
        let comun = "version;evento;epoch;magic;simbolo;timeframe;deal;posicion;direccion;lotes;precio;beneficio;swap;comision;motivo;comentario\n\
            1;inicio;1767225600;910000114;GBPUSD;H4;0;0;;0;0;0;0;0;arranque;huella a\n\
            version;evento;epoch;magic;simbolo;timeframe;deal;posicion;direccion;lotes;precio;beneficio;swap;comision;motivo;comentario\n\
            1;inicio;1767225601;910000120;GBPUSD;H4;0;0;;0;0;0;0;0;arranque;huella b\n\
            1;apertura;1767312000;910000114;GBPUSD;H4;1001;501;venta;0.10;1.27000;0;0;0;experto;\n\
            1;apertura;1767315600;910000120;GBPUSD;H4;2001;601;venta;0.10;1.27100;0;0;0;experto;\n\
            1;cierre;1767398400;910000114;GBPUSD;H4;1002;501;compra;0.10;1.26000;100.00;0;0;objetivo;\n\
            1;cierre;1767402000;910000120;GBPUSD;H4;2002;601;compra;0.10;1.28100;-100.00;0;0;stop;\n";
        let (eventos, descartadas) = parse_demo_log(comun).unwrap();
        assert_eq!(eventos.len(), 6);
        assert_eq!(descartadas, 0, "la cabecera repetida no es una linea rota");

        let conn = Connection::open_in_memory().unwrap();
        crate::engine::datastore::init_schema(&conn).unwrap();
        assert_eq!(import_demo_events(&conn, &eventos).unwrap(), (6, 0));
        assert_eq!(import_demo_events(&conn, &eventos).unwrap(), (0, 6));

        let resumen = demo_summary(&conn).unwrap();
        assert_eq!(resumen.len(), 2, "una fila por magic");
        assert_eq!(resumen[0]["magic"], 910000114);
        assert_eq!(resumen[0]["cerradas"], 1);
        assert_eq!(resumen[0]["beneficioNeto"], 100.0);
        assert_eq!(resumen[1]["magic"], 910000120);
        assert_eq!(resumen[1]["beneficioNeto"], -100.0);
    }

    #[test]
    fn fichero_ajeno_da_error_legible() {
        assert!(parse_demo_log("").unwrap_err().contains("vacío"));
        assert!(parse_demo_log("hola;mundo\n").unwrap_err().contains("demo.csv"));
    }
}
