//! engine/ticks.rs — importador de ticks exportados de MetaTrader 5.
//!
//! Formato verificado contra una muestra real de MT5 (2026-12-23): fichero
//! separado por tabuladores, CRLF, cabecera
//! `<DATE> <TIME> <BID> <ASK> <LAST> <VOLUME> <FLAGS>` y filas como
//! `2026.01.02  00:01:00.933  1.34640  1.34731           6`.
//! MT5 deja BID o ASK en blanco según qué cambió en ese tick (en la muestra:
//! flags 6 = ambos, 2 = solo bid, 4 = solo ask), así que el importador
//! arrastra el último bid/ask conocidos para resolver cada tick.
//!
//! La hora es la del servidor del broker tal cual viene en el fichero, sin
//! convertir a ninguna zona horaria: `time_ms` es esa hora ingenua expresada
//! como milisegundos desde el epoch. Convertirla (cuando se conozca la zona
//! del servidor, decisión D10) es trabajo de una iteración posterior; aquí
//! no se inventa ningún desfase.
//!
//! El parser es en streaming (BufRead + callback por tick) porque el
//! histórico real serán años de ticks: no hace falta cargarlo entero en
//! memoria para validarlo o agregarlo a velas. El original nunca se altera;
//! el informe describe lo que hay, incluidos los problemas.

use std::io::{BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use serde::Serialize;

use super::datastore::{days_from_civil, tf_minutes};
use super::types::Bar;

/// Un tick con bid y ask ya resueltos (arrastrados si MT5 los dejó en blanco).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tick {
    /// Hora del servidor en milisegundos, sin convertir de zona horaria.
    pub time_ms: i64,
    pub bid: f64,
    pub ask: f64,
    /// El campo BID venía relleno en esta fila (el bid cambió en este tick).
    /// Es lo que MT5 cuenta en el tickvol de sus velas.
    pub bid_changed: bool,
    /// El campo ASK venía relleno en esta fila (el ask cambió en este tick).
    pub ask_changed: bool,
    /// FLAGS crudos de MT5 si la columna existe y parsea; solo informativo,
    /// el arrastre se decide por los campos presentes, no por los flags.
    pub flags: Option<i64>,
}

impl Tick {
    pub fn spread(&self) -> f64 {
        self.ask - self.bid
    }
}

/// Informe de validación de un fichero de ticks, en el espíritu del
/// `ImportReport` de velas: no aborta por filas malas, las cuenta y avisa.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TickImportReport {
    /// Filas de datos leídas (sin contar cabecera ni líneas en blanco).
    pub total_rows: i64,
    /// Ticks útiles emitidos (bid y ask resueltos).
    pub ticks: i64,
    pub skipped: i64,
    pub skipped_reasons: TickSkipReasons,
    /// Primer y último tick útil, hora servidor en ms (0 si no hay ninguno,
    /// pero en ese caso la importación devuelve error).
    pub date_from_ms: i64,
    pub date_to_ms: i64,
    /// Ticks con hora anterior a la del tick útil precedente.
    pub desordenados: i64,
    /// Duplicados exactos consecutivos (misma hora, bid y ask que el tick
    /// útil anterior). En streaming solo se comparan vecinos; un duplicado
    /// no consecutivo aparecería además como desorden temporal.
    pub duplicados_exactos: i64,
    /// Ticks con bid > ask (spread negativo).
    pub bid_mayor_ask: i64,
    pub spread_cero: i64,
    pub spread_min: f64,
    /// Mediana del spread. Exacta hasta 100 000 ticks; por encima se estima
    /// con una muestra reservoir determinista de ese tamaño.
    pub spread_mediano: f64,
    pub spread_p95: f64,
    pub spread_max: f64,
    /// Mayor hueco entre ticks útiles consecutivos, en ms. Incluye cierres
    /// de mercado (fines de semana, festivos): es un dato, no un error.
    pub hueco_max_ms: i64,
    /// Ticks útiles en sábado o domingo según la fecha del servidor.
    pub ticks_fin_semana: i64,
    pub avisos: Vec<String>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TickSkipReasons {
    /// Menos columnas de las que la cabecera promete.
    pub malformed_columns: i64,
    pub invalid_timestamp: i64,
    /// Bid o ask presente pero no numérico, no finito o <= 0.
    pub invalid_price: i64,
    /// Ni bid ni ask en la fila, o falta el lado contrario y aún no se ha
    /// visto ninguno que arrastrar (p. ej. el primer tick solo trae bid).
    pub sin_cotizacion_completa: i64,
}

/// Muestra reservoir para la mediana/p95 del spread sin guardar todos los
/// spreads de años de ticks. Determinista (LCG propio) para que el informe
/// sea reproducible entre ejecuciones.
struct SpreadSample {
    values: Vec<f64>,
    seen: u64,
    state: u64,
}

impl SpreadSample {
    const CAP: usize = 100_000;

    fn new() -> Self {
        Self { values: Vec::new(), seen: 0, state: 0x9E37_79B9_7F4A_7C15 }
    }

    fn push(&mut self, v: f64) {
        self.seen += 1;
        if self.values.len() < Self::CAP {
            self.values.push(v);
            return;
        }
        // Algoritmo R de reservoir sampling.
        self.state = self.state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let j = (self.state >> 33) % self.seen;
        if (j as usize) < Self::CAP {
            self.values[j as usize] = v;
        }
    }

    fn percentile(&mut self, p: f64) -> f64 {
        if self.values.is_empty() {
            return 0.0;
        }
        self.values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let idx = ((self.values.len() as f64 - 1.0) * p).round() as usize;
        self.values[idx]
    }
}

struct TickColumns {
    date: usize,
    time: usize,
    bid: usize,
    ask: usize,
    flags: Option<usize>,
    max_index: usize,
}

fn header_name(field: &str) -> String {
    field
        .trim_start_matches('\u{feff}')
        .trim()
        .trim_matches('"')
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .to_ascii_lowercase()
}

fn detect_delimiter(line: &str) -> char {
    ['\t', ';', ',']
        .into_iter()
        .max_by_key(|d| line.matches(*d).count())
        .filter(|d| line.contains(*d))
        .unwrap_or('\t')
}

/// La cabecera manda: sin columnas date/time/bid/ask no es un export de
/// ticks de MT5 (p. ej. un fichero de velas H1 trae open/high/low/close y
/// se rechaza aquí con un error claro en vez de importar basura).
fn tick_columns(header: &str, delimiter: char) -> Result<TickColumns, String> {
    let names: Vec<String> = header.split(delimiter).map(header_name).collect();
    let find = |aliases: &[&str]| names.iter().position(|n| aliases.contains(&n.as_str()));
    let (Some(date), Some(time), Some(bid), Some(ask)) = (
        find(&["date"]),
        find(&["time"]),
        find(&["bid"]),
        find(&["ask"]),
    ) else {
        return Err(format!(
            "no parece un fichero de ticks de MT5: la cabecera debe traer \
             <DATE> <TIME> <BID> <ASK> y trae «{}»",
            header.trim()
        ));
    };
    let flags = find(&["flags"]);
    let max_index = [date, time, bid, ask, flags.unwrap_or(0)].into_iter().max().unwrap();
    Ok(TickColumns { date, time, bid, ask, flags, max_index })
}

fn parse_price(field: &str, decimal_comma: bool) -> Option<f64> {
    let field = field.trim().trim_matches('"');
    if field.is_empty() {
        return None;
    }
    let normalized;
    let text = if decimal_comma {
        normalized = field.replace(',', ".");
        &normalized
    } else {
        field
    };
    text.parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0)
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// `2026.01.02` + `00:01:00.933` -> ms de hora servidor sin convertir.
/// Acepta también `-` o `/` en la fecha y fracción de segundo opcional
/// (se rellena o trunca a milisegundos).
fn parse_tick_time_ms(date: &str, time: &str) -> Option<i64> {
    let dp: Vec<&str> = date.trim().split(['.', '-', '/']).collect();
    if dp.len() != 3 {
        return None;
    }
    let (y, mo, d) = (
        dp[0].parse::<i64>().ok()?,
        dp[1].parse::<i64>().ok()?,
        dp[2].parse::<i64>().ok()?,
    );
    if y < 1000 || !(1..=12).contains(&mo) || d < 1 || d > days_in_month(y, mo) {
        return None;
    }
    let (hms, frac_ms) = match time.trim().split_once('.') {
        Some((hms, frac)) => {
            if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let mut digits = frac.to_string();
            digits.truncate(3);
            while digits.len() < 3 {
                digits.push('0');
            }
            (hms, digits.parse::<i64>().ok()?)
        }
        None => (time.trim(), 0),
    };
    let tp: Vec<&str> = hms.split(':').collect();
    if tp.len() != 3 {
        return None;
    }
    let (h, mi, se) = (
        tp[0].parse::<i64>().ok()?,
        tp[1].parse::<i64>().ok()?,
        tp[2].parse::<i64>().ok()?,
    );
    if !(0..24).contains(&h) || !(0..60).contains(&mi) || !(0..60).contains(&se) {
        return None;
    }
    let days = days_from_civil(y, mo, d);
    Some(((days * 86_400 + h * 3600 + mi * 60 + se) * 1000) + frac_ms)
}

/// Sábado o domingo según la fecha ingenua del servidor.
fn es_fin_de_semana(time_ms: i64) -> bool {
    // El epoch (1970-01-01) fue jueves: (días + 4) % 7 da 0=domingo..6=sábado.
    let days = time_ms.div_euclid(86_400_000);
    matches!((days + 4).rem_euclid(7), 0 | 6)
}

/// Parsea ticks MT5 en streaming llamando a `on_tick` por cada tick útil y
/// devuelve el informe de validación. No ordena ni limpia nada: si el
/// fichero viene desordenado, los ticks salen tal cual y el informe lo dice.
pub fn parse_mt5_ticks<R: BufRead>(
    reader: R,
    on_tick: &mut dyn FnMut(&Tick),
) -> Result<TickImportReport, String> {
    let mut lines = reader.lines();
    // Primera línea no vacía = cabecera. Sin ella no hay forma de saber qué
    // es cada columna, y el export de MT5 siempre la trae.
    let header = loop {
        match lines.next() {
            None => return Err("fichero de ticks vacío: falta la cabecera de MT5".into()),
            Some(Err(e)) => return Err(e.to_string()),
            Some(Ok(line)) if line.trim().is_empty() => continue,
            Some(Ok(line)) => break line,
        }
    };
    let delimiter = detect_delimiter(&header);
    let decimal_comma = delimiter == ';';
    let columns = tick_columns(&header, delimiter)?;

    let mut report = TickImportReport {
        total_rows: 0,
        ticks: 0,
        skipped: 0,
        skipped_reasons: TickSkipReasons::default(),
        date_from_ms: 0,
        date_to_ms: 0,
        desordenados: 0,
        duplicados_exactos: 0,
        bid_mayor_ask: 0,
        spread_cero: 0,
        spread_min: f64::INFINITY,
        spread_mediano: 0.0,
        spread_p95: 0.0,
        spread_max: f64::NEG_INFINITY,
        hueco_max_ms: 0,
        ticks_fin_semana: 0,
        avisos: Vec::new(),
    };
    let mut spreads = SpreadSample::new();
    let mut last_bid: Option<f64> = None;
    let mut last_ask: Option<f64> = None;
    let mut prev: Option<Tick> = None;

    for line in lines {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        report.total_rows += 1;
        let fields: Vec<&str> = line.split(delimiter).collect();
        if fields.len() <= columns.max_index {
            report.skipped += 1;
            report.skipped_reasons.malformed_columns += 1;
            continue;
        }
        let Some(time_ms) = parse_tick_time_ms(fields[columns.date], fields[columns.time])
        else {
            report.skipped += 1;
            report.skipped_reasons.invalid_timestamp += 1;
            continue;
        };
        let bid_field = fields[columns.bid].trim();
        let ask_field = fields[columns.ask].trim();
        let bid = if bid_field.is_empty() {
            None
        } else {
            match parse_price(bid_field, decimal_comma) {
                Some(v) => Some(v),
                None => {
                    report.skipped += 1;
                    report.skipped_reasons.invalid_price += 1;
                    continue;
                }
            }
        };
        let ask = if ask_field.is_empty() {
            None
        } else {
            match parse_price(ask_field, decimal_comma) {
                Some(v) => Some(v),
                None => {
                    report.skipped += 1;
                    report.skipped_reasons.invalid_price += 1;
                    continue;
                }
            }
        };
        // El lado presente actualiza el arrastre aunque el tick no se pueda
        // emitir todavía (p. ej. el primer tick solo trae bid).
        if bid.is_some() {
            last_bid = bid;
        }
        if ask.is_some() {
            last_ask = ask;
        }
        let (Some(resolved_bid), Some(resolved_ask)) = (last_bid, last_ask) else {
            report.skipped += 1;
            report.skipped_reasons.sin_cotizacion_completa += 1;
            continue;
        };
        if bid.is_none() && ask.is_none() {
            report.skipped += 1;
            report.skipped_reasons.sin_cotizacion_completa += 1;
            continue;
        }
        let tick = Tick {
            time_ms,
            bid: resolved_bid,
            ask: resolved_ask,
            bid_changed: bid.is_some(),
            ask_changed: ask.is_some(),
            flags: columns
                .flags
                .and_then(|i| fields[i].trim().parse::<i64>().ok()),
        };

        if report.ticks == 0 {
            report.date_from_ms = time_ms;
        }
        report.date_to_ms = time_ms;
        report.ticks += 1;
        if let Some(p) = prev {
            if time_ms < p.time_ms {
                report.desordenados += 1;
            } else {
                report.hueco_max_ms = report.hueco_max_ms.max(time_ms - p.time_ms);
            }
            if time_ms == p.time_ms && tick.bid == p.bid && tick.ask == p.ask {
                report.duplicados_exactos += 1;
            }
        }
        let spread = tick.spread();
        if tick.bid > tick.ask {
            report.bid_mayor_ask += 1;
        }
        if spread == 0.0 {
            report.spread_cero += 1;
        }
        report.spread_min = report.spread_min.min(spread);
        report.spread_max = report.spread_max.max(spread);
        spreads.push(spread);
        if es_fin_de_semana(time_ms) {
            report.ticks_fin_semana += 1;
        }
        prev = Some(tick);
        on_tick(&tick);
    }

    if report.ticks == 0 {
        return Err(format!(
            "fichero de ticks sin ticks útiles: {} filas leídas, {} descartadas",
            report.total_rows, report.skipped
        ));
    }
    report.spread_mediano = spreads.percentile(0.5);
    report.spread_p95 = spreads.percentile(0.95);

    let mut avisos: Vec<String> = Vec::new();
    if report.skipped > 0 {
        avisos.push(format!(
            "{} filas descartadas por estar mal formadas o tener datos inválidos",
            report.skipped
        ));
    }
    if report.desordenados > 0 {
        avisos.push(format!(
            "{} ticks desordenados en el tiempo (hora anterior a la del tick previo)",
            report.desordenados
        ));
    }
    if report.duplicados_exactos > 0 {
        avisos.push(format!("{} duplicados exactos consecutivos", report.duplicados_exactos));
    }
    if report.bid_mayor_ask > 0 {
        avisos.push(format!(
            "{} ticks con bid mayor que ask (spread negativo)",
            report.bid_mayor_ask
        ));
    }
    if report.spread_cero > 0 {
        avisos.push(format!("{} ticks con spread cero", report.spread_cero));
    }
    if report.ticks_fin_semana > 0 {
        avisos.push(format!(
            "{} ticks en fin de semana (según la hora del servidor)",
            report.ticks_fin_semana
        ));
    }
    if avisos.is_empty() {
        avisos.push("sin avisos: el fichero es limpio".to_string());
    }
    report.avisos = avisos;
    Ok(report)
}

/// Conveniencia para ficheros pequeños o tests: recoge todos los ticks.
/// Para el histórico real, mejor `parse_mt5_ticks` con un callback que
/// agregue o almacene sobre la marcha. Aún sin uso en la app: lo consumirá
/// el comando de importación cuando exista la UI de ticks.
#[allow(dead_code)]
pub fn import_mt5_ticks(path: &Path) -> Result<(Vec<Tick>, TickImportReport), String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let reader = std::io::BufReader::new(file);
    let mut ticks: Vec<Tick> = Vec::new();
    let report = parse_mt5_ticks(reader, &mut |t| ticks.push(*t))?;
    Ok((ticks, report))
}

/// Agregador en streaming de ticks bid a velas de un timeframe.
///
/// Solo cuentan los ticks con cambio de bid: open/high/low/close salen de
/// esos bids y `volume` de la vela es el tickvol (nº de ticks con cambio de
/// bid), que es como MT5 construye sus velas — verificado 24/24 en H1
/// contra la muestra real. Un cubo sin cambios de bid no genera vela.
/// Los cubos se alinean al epoch de la hora servidor ingenua, igual que el
/// resample de velas; por eso solo se aceptan timeframes que dividen el día
/// (m1..d1): w1/mn1 necesitan calendario, no aritmética de epoch.
/// Asume ticks en orden temporal (el informe avisa si no lo están); un tick
/// de un cubo ya cerrado se ignora en vez de reescribir la vela emitida.
pub struct TickBarAggregator {
    bucket_ms: i64,
    current: Option<Bar>,
}

impl TickBarAggregator {
    pub fn new(timeframe: &str) -> Result<Self, String> {
        let minutes = tf_minutes(timeframe)
            .filter(|m| *m <= 1440 && 1440 % *m == 0)
            .ok_or_else(|| {
                format!("'{timeframe}' no se puede agregar desde ticks (usa m1, m5, m15, m30, h1, h4 o d1)")
            })?;
        Ok(Self { bucket_ms: minutes * 60_000, current: None })
    }

    /// Alimenta un tick; devuelve la vela anterior cuando el tick abre un
    /// cubo nuevo y la anterior queda cerrada.
    pub fn push(&mut self, tick: &Tick) -> Option<Bar> {
        if !tick.bid_changed {
            return None;
        }
        let bucket = tick.time_ms.div_euclid(self.bucket_ms) * self.bucket_ms;
        match self.current.as_mut() {
            Some(bar) if bar.time * 1000 == bucket => {
                bar.high = bar.high.max(tick.bid);
                bar.low = bar.low.min(tick.bid);
                bar.close = tick.bid;
                bar.volume += 1.0;
                None
            }
            Some(bar) if bucket < bar.time * 1000 => None, // cubo ya cerrado
            _ => {
                let closed = self.current.replace(Bar {
                    time: bucket / 1000,
                    open: tick.bid,
                    high: tick.bid,
                    low: tick.bid,
                    close: tick.bid,
                    volume: 1.0,
                });
                closed
            }
        }
    }

    /// Cierra y devuelve la última vela en curso, si la hay.
    pub fn finish(&mut self) -> Option<Bar> {
        self.current.take()
    }

    /// Duración de cada vela en ms.
    pub fn bucket_ms(&self) -> i64 { self.bucket_ms }

    /// Fin (exclusivo) del cubo de la vela en curso, en ms de hora servidor.
    /// El motor tick lo usa para cerrar la vela por tiempo aunque el tick
    /// que cruza el límite solo traiga ask, como hace MT5 con su nueva vela.
    pub fn current_bucket_end_ms(&self) -> Option<i64> {
        self.current.as_ref().map(|bar| bar.time * 1000 + self.bucket_ms)
    }

    /// Cierra la vela en curso y la devuelve (cierre por tiempo).
    pub fn take_current(&mut self) -> Option<Bar> {
        self.current.take()
    }
}

/// Agrega una lista de ticks a velas del timeframe dado (p. ej. "h1" para
/// contrastar con las velas exportadas de MT5).
#[cfg(test)]
pub fn aggregate_ticks(ticks: &[Tick], timeframe: &str) -> Result<Vec<Bar>, String> {
    let mut agg = TickBarAggregator::new(timeframe)?;
    let mut bars: Vec<Bar> = Vec::new();
    for tick in ticks {
        if let Some(bar) = agg.push(tick) {
            bars.push(bar);
        }
    }
    if let Some(bar) = agg.finish() {
        bars.push(bar);
    }
    Ok(bars)
}

// ── Almacenamiento local de ticks (.sqt) ─────────────────────────────
//
// Formato binario propio, versionado y en streaming en los dos sentidos:
// años de ticks no se cargan enteros en memoria ni al escribir ni al leer.
//
// Cabecera fija de 48 bytes (little-endian):
//   0..4   magia "SQTK"
//   4..6   versión u16 (= 1)
//   6..8   longitud de cabecera u16 (= 48)
//   8..16  nº total de ticks u64        (se parchea al finalizar)
//   16..24 primer tick, hora servidor en ms i64 (se parchea al finalizar)
//   24..32 último tick, hora servidor en ms i64 (se parchea al finalizar)
//   32..36 exponente de escala de precios u32 (= 8: precios × 10^8)
//   36..40 finalizado u32 (0 mientras se escribe, 1 al cerrar bien)
//   40..48 reservado (ceros)
//
// Después, bloques de hasta 8192 ticks. Cada bloque:
//   u32 longitud del payload, u32 nº de ticks del bloque,
//   u64 checksum FNV-1a del payload, y el payload.
// El lector verifica el checksum del bloque ANTES de emitir sus ticks, así
// un bloque corrupto no entrega ticks a medias; la memoria usada es la de
// un bloque, no la del fichero.
//
// Cada tick en el payload, con varints LEB128 y zigzag para los firmados:
//   delta de tiempo en ms respecto al tick anterior (puede ser negativo:
//   el desorden del original se conserva, no se limpia),
//   delta del bid escalado (bid × 10^8) respecto al tick anterior,
//   spread escalado firmado (ask − bid) × 10^8,
//   byte de marcas: bit0 bid cambió, bit1 ask cambió, bit2 hay FLAGS,
//   y si hay FLAGS, su valor como varint zigzag.
// Con precios típicos de forex (5 decimales) son unos 7 bytes por tick.
// Los precios se guardan como enteros escalados: si un precio no es
// representable con 8 decimales, la escritura falla con un error claro en
// vez de redondearlo en silencio.
//
// Cierre: tráiler de 16 bytes, magia "SQEND001" + nº total de ticks u64.
// Un fichero sin tráiler, sin finalizar, con otra versión o con un bloque
// truncado/corrupto se rechaza con un error claro en español.

const TICK_STORE_MAGIC: &[u8; 4] = b"SQTK";
const TICK_STORE_TRAILER: &[u8; 8] = b"SQEND001";
const TICK_STORE_VERSION: u16 = 1;
const TICK_STORE_HEADER_LEN: u16 = 48;
const TICK_STORE_PRICE_SCALE_EXP: u32 = 8;
const TICK_STORE_PRICE_SCALE: f64 = 100_000_000.0;
const TICK_STORE_BLOCK_TICKS: u32 = 8192;
const TICK_STORE_MAX_BLOCK_BYTES: u32 = 16 * 1024 * 1024;

/// Metadatos de un fichero de ticks almacenado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TickStoreMeta {
    pub version: u16,
    pub ticks: i64,
    pub date_from_ms: i64,
    pub date_to_ms: i64,
}

fn fnv1a(data: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in data {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn write_uvarint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn write_svarint(out: &mut Vec<u8>, value: i64) {
    write_uvarint(out, ((value << 1) ^ (value >> 63)) as u64);
}

/// Lector de varints sobre el payload de un bloque ya verificado.
struct PayloadReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl PayloadReader<'_> {
    fn uvarint(&mut self) -> Result<u64, String> {
        let mut value: u64 = 0;
        let mut shift = 0u32;
        loop {
            let byte = *self
                .data
                .get(self.pos)
                .ok_or("fichero de ticks corrupto: bloque truncado")?;
            self.pos += 1;
            if shift == 63 && byte > 1 {
                return Err("fichero de ticks corrupto: número demasiado grande".into());
            }
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
            shift += 7;
            if shift >= 64 {
                return Err("fichero de ticks corrupto: número demasiado grande".into());
            }
        }
    }

    fn svarint(&mut self) -> Result<i64, String> {
        let raw = self.uvarint()?;
        Ok(((raw >> 1) as i64) ^ -((raw & 1) as i64))
    }

    fn byte(&mut self) -> Result<u8, String> {
        let byte = *self
            .data
            .get(self.pos)
            .ok_or("fichero de ticks corrupto: bloque truncado")?;
        self.pos += 1;
        Ok(byte)
    }
}

fn scale_price(price: f64) -> Result<i64, String> {
    if !price.is_finite() || price <= 0.0 {
        return Err(format!("precio de tick no válido para almacenar: {price}"));
    }
    let scaled = price * TICK_STORE_PRICE_SCALE;
    let rounded = scaled.round();
    // Tolerancia al error de representación f64, pero no a perder decimales:
    // un precio con más de 8 decimales se rechaza en vez de redondearse.
    if (scaled - rounded).abs() > (scaled.abs() * 1e-12).max(1e-3) {
        return Err(format!(
            "precio {price} con más de 8 decimales: no se puede almacenar sin perder precisión"
        ));
    }
    if rounded.abs() > 9.0e18 {
        return Err(format!("precio de tick demasiado grande para almacenar: {price}"));
    }
    Ok(rounded as i64)
}

/// Escritor en streaming del formato .sqt. Necesita `Seek` para parchear la
/// cabecera al finalizar; el fichero solo se marca finalizado si `finish`
/// completa, así una importación interrumpida no parece un dataset válido.
pub struct TickStoreWriter<W: Write + Seek> {
    writer: BufWriter<W>,
    payload: Vec<u8>,
    block_ticks: u32,
    ticks: i64,
    date_from_ms: i64,
    date_to_ms: i64,
    prev_time_ms: i64,
    prev_bid_scaled: i64,
}

impl<W: Write + Seek> TickStoreWriter<W> {
    pub fn new(inner: W) -> Result<Self, String> {
        let mut writer = BufWriter::new(inner);
        let mut header = [0u8; TICK_STORE_HEADER_LEN as usize];
        header[0..4].copy_from_slice(TICK_STORE_MAGIC);
        header[4..6].copy_from_slice(&TICK_STORE_VERSION.to_le_bytes());
        header[6..8].copy_from_slice(&TICK_STORE_HEADER_LEN.to_le_bytes());
        header[32..36].copy_from_slice(&TICK_STORE_PRICE_SCALE_EXP.to_le_bytes());
        writer
            .write_all(&header)
            .map_err(|e| format!("no se pudo escribir la cabecera de ticks: {e}"))?;
        Ok(Self {
            writer,
            payload: Vec::with_capacity(64 * 1024),
            block_ticks: 0,
            ticks: 0,
            date_from_ms: 0,
            date_to_ms: 0,
            prev_time_ms: 0,
            prev_bid_scaled: 0,
        })
    }

    pub fn push(&mut self, tick: &Tick) -> Result<(), String> {
        let bid_scaled = scale_price(tick.bid)?;
        let ask_scaled = scale_price(tick.ask)?;
        write_svarint(&mut self.payload, tick.time_ms.wrapping_sub(self.prev_time_ms));
        write_svarint(&mut self.payload, bid_scaled.wrapping_sub(self.prev_bid_scaled));
        write_svarint(&mut self.payload, ask_scaled.wrapping_sub(bid_scaled));
        let mut marks = 0u8;
        if tick.bid_changed {
            marks |= 1;
        }
        if tick.ask_changed {
            marks |= 2;
        }
        if tick.flags.is_some() {
            marks |= 4;
        }
        self.payload.push(marks);
        if let Some(flags) = tick.flags {
            write_svarint(&mut self.payload, flags);
        }
        self.prev_time_ms = tick.time_ms;
        self.prev_bid_scaled = bid_scaled;
        if self.ticks == 0 {
            self.date_from_ms = tick.time_ms;
        }
        self.date_to_ms = tick.time_ms;
        self.ticks += 1;
        self.block_ticks += 1;
        if self.block_ticks >= TICK_STORE_BLOCK_TICKS {
            self.flush_block()?;
        }
        Ok(())
    }

    fn flush_block(&mut self) -> Result<(), String> {
        if self.block_ticks == 0 {
            return Ok(());
        }
        let mut block_header = [0u8; 16];
        block_header[0..4].copy_from_slice(&(self.payload.len() as u32).to_le_bytes());
        block_header[4..8].copy_from_slice(&self.block_ticks.to_le_bytes());
        block_header[8..16].copy_from_slice(&fnv1a(&self.payload).to_le_bytes());
        self.writer
            .write_all(&block_header)
            .and_then(|()| self.writer.write_all(&self.payload))
            .map_err(|e| format!("no se pudo escribir el bloque de ticks: {e}"))?;
        self.payload.clear();
        self.block_ticks = 0;
        Ok(())
    }

    /// Cierra el fichero: último bloque, cabecera parcheada y tráiler.
    /// Devuelve los metadatos y el tamaño total en bytes.
    pub fn finish(mut self) -> Result<(TickStoreMeta, u64), String> {
        self.flush_block()?;
        self.writer
            .flush()
            .map_err(|e| format!("no se pudo cerrar el fichero de ticks: {e}"))?;
        let inner = self.writer.get_mut();
        inner
            .seek(SeekFrom::Start(8))
            .and_then(|_| inner.write_all(&(self.ticks as u64).to_le_bytes()))
            .and_then(|_| inner.write_all(&self.date_from_ms.to_le_bytes()))
            .and_then(|_| inner.write_all(&self.date_to_ms.to_le_bytes()))
            .and_then(|_| inner.seek(SeekFrom::Start(36)))
            .and_then(|_| inner.write_all(&1u32.to_le_bytes()))
            .and_then(|_| inner.seek(SeekFrom::End(0)))
            .and_then(|_| inner.write_all(TICK_STORE_TRAILER))
            .and_then(|_| inner.write_all(&(self.ticks as u64).to_le_bytes()))
            .and_then(|_| inner.flush())
            .map_err(|e| format!("no se pudo finalizar el fichero de ticks: {e}"))?;
        let bytes = inner
            .seek(SeekFrom::End(0))
            .map_err(|e| format!("no se pudo medir el fichero de ticks: {e}"))?;
        Ok((
            TickStoreMeta {
                version: TICK_STORE_VERSION,
                ticks: self.ticks,
                date_from_ms: self.date_from_ms,
                date_to_ms: self.date_to_ms,
            },
            bytes,
        ))
    }
}

fn read_exact_or_corrupt<R: Read>(reader: &mut R, buf: &mut [u8], que: &str) -> Result<(), String> {
    reader
        .read_exact(buf)
        .map_err(|_| format!("fichero de ticks corrupto o incompleto: falta {que}"))
}

/// Lee un fichero .sqt en streaming llamando a `on_tick` por cada tick.
/// Verifica versión, finalización, checksum de cada bloque antes de emitir
/// sus ticks, y que el total y el rango coinciden con la cabecera.
pub fn read_tick_store<R: Read>(
    reader: R,
    on_tick: &mut dyn FnMut(&Tick),
) -> Result<TickStoreMeta, String> {
    let mut reader = BufReader::new(reader);
    let mut header = [0u8; TICK_STORE_HEADER_LEN as usize];
    read_exact_or_corrupt(&mut reader, &mut header, "la cabecera")?;
    if &header[0..4] != TICK_STORE_MAGIC {
        return Err("no es un fichero de ticks de SophieQuant (.sqt)".into());
    }
    let version = u16::from_le_bytes(header[4..6].try_into().unwrap());
    if version != TICK_STORE_VERSION {
        return Err(format!(
            "versión de fichero de ticks no soportada: {version} (esta versión de SophieQuant lee la {TICK_STORE_VERSION})"
        ));
    }
    let header_len = u16::from_le_bytes(header[6..8].try_into().unwrap());
    if header_len != TICK_STORE_HEADER_LEN {
        return Err("fichero de ticks corrupto: cabecera inesperada".into());
    }
    let total = u64::from_le_bytes(header[8..16].try_into().unwrap());
    let date_from_ms = i64::from_le_bytes(header[16..24].try_into().unwrap());
    let date_to_ms = i64::from_le_bytes(header[24..32].try_into().unwrap());
    let scale_exp = u32::from_le_bytes(header[32..36].try_into().unwrap());
    if scale_exp != TICK_STORE_PRICE_SCALE_EXP {
        return Err(format!(
            "fichero de ticks con escala de precios no soportada: 10^{scale_exp}"
        ));
    }
    let finalized = u32::from_le_bytes(header[36..40].try_into().unwrap());
    if finalized != 1 {
        return Err(
            "fichero de ticks incompleto: la importación no llegó a finalizarse".into(),
        );
    }

    let mut ticks: i64 = 0;
    let mut first_ms: i64 = 0;
    let mut last_ms: i64 = 0;
    let mut prev_time_ms: i64 = 0;
    let mut prev_bid_scaled: i64 = 0;
    loop {
        let mut first8 = [0u8; 8];
        read_exact_or_corrupt(&mut reader, &mut first8, "el cierre del fichero")?;
        if &first8 == TICK_STORE_TRAILER {
            let mut total_bytes = [0u8; 8];
            read_exact_or_corrupt(&mut reader, &mut total_bytes, "el total de ticks del cierre")?;
            let trailer_total = u64::from_le_bytes(total_bytes);
            if trailer_total != total || ticks as u64 != total {
                return Err(format!(
                    "fichero de ticks corrupto: la cabecera anuncia {total} ticks y se han leído {ticks}"
                ));
            }
            if ticks > 0 && (first_ms != date_from_ms || last_ms != date_to_ms) {
                return Err(
                    "fichero de ticks corrupto: el rango de fechas no coincide con la cabecera"
                        .into(),
                );
            }
            return Ok(TickStoreMeta {
                version,
                ticks,
                date_from_ms,
                date_to_ms,
            });
        }
        let payload_len = u32::from_le_bytes(first8[0..4].try_into().unwrap());
        let block_ticks = u32::from_le_bytes(first8[4..8].try_into().unwrap());
        if payload_len > TICK_STORE_MAX_BLOCK_BYTES || block_ticks > TICK_STORE_BLOCK_TICKS {
            return Err("fichero de ticks corrupto: bloque con tamaño imposible".into());
        }
        let mut checksum_bytes = [0u8; 8];
        read_exact_or_corrupt(&mut reader, &mut checksum_bytes, "el checksum de un bloque")?;
        let checksum = u64::from_le_bytes(checksum_bytes);
        let mut payload = vec![0u8; payload_len as usize];
        read_exact_or_corrupt(&mut reader, &mut payload, "un bloque de ticks")?;
        if fnv1a(&payload) != checksum {
            return Err("fichero de ticks corrupto: un bloque no supera su checksum".into());
        }
        let mut cursor = PayloadReader { data: &payload, pos: 0 };
        for _ in 0..block_ticks {
            let time_ms = prev_time_ms.wrapping_add(cursor.svarint()?);
            let bid_scaled = prev_bid_scaled.wrapping_add(cursor.svarint()?);
            let spread_scaled = cursor.svarint()?;
            let marks = cursor.byte()?;
            let flags = if marks & 4 != 0 {
                Some(cursor.svarint()?)
            } else {
                None
            };
            let tick = Tick {
                time_ms,
                bid: bid_scaled as f64 / TICK_STORE_PRICE_SCALE,
                ask: bid_scaled.wrapping_add(spread_scaled) as f64 / TICK_STORE_PRICE_SCALE,
                bid_changed: marks & 1 != 0,
                ask_changed: marks & 2 != 0,
                flags,
            };
            if ticks == 0 {
                first_ms = time_ms;
            }
            last_ms = time_ms;
            prev_time_ms = time_ms;
            prev_bid_scaled = bid_scaled;
            ticks += 1;
            on_tick(&tick);
        }
        if cursor.pos != payload.len() {
            return Err("fichero de ticks corrupto: sobran bytes en un bloque".into());
        }
    }
}

/// Lee un fichero .sqt de disco en streaming.
pub fn read_tick_store_file(
    path: &Path,
    on_tick: &mut dyn FnMut(&Tick),
) -> Result<TickStoreMeta, String> {
    let file = std::fs::File::open(path)
        .map_err(|e| format!("no se pudo abrir el fichero de ticks {}: {e}", path.display()))?;
    read_tick_store(file, on_tick)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn parse(text: &str) -> Result<(Vec<Tick>, TickImportReport), String> {
        let mut ticks: Vec<Tick> = Vec::new();
        let report = parse_mt5_ticks(Cursor::new(text.as_bytes()), &mut |t| ticks.push(*t))?;
        Ok((ticks, report))
    }

    const HEADER: &str = "<DATE>\t<TIME>\t<BID>\t<ASK>\t<LAST>\t<VOLUME>\t<FLAGS>\r\n";

    #[test]
    fn arrastra_bid_y_ask_en_blanco_con_crlf_y_flags() {
        // flags 6 = ambos, 4 = solo ask (bid en blanco), 2 = solo bid.
        let text = format!(
            "{HEADER}\
             2026.01.02\t00:01:00.933\t1.34640\t1.34731\t\t\t6\r\n\
             2026.01.02\t00:01:01.100\t\t1.34720\t\t\t4\r\n\
             2026.01.02\t00:01:02.500\t1.34655\t\t\t\t2\r\n"
        );
        let (ticks, report) = parse(&text).unwrap();
        assert_eq!(report.total_rows, 3);
        assert_eq!(report.ticks, 3);
        assert_eq!(report.skipped, 0);
        assert_eq!(ticks[0].bid, 1.34640);
        assert_eq!(ticks[0].ask, 1.34731);
        assert!(ticks[0].bid_changed && ticks[0].ask_changed);
        assert_eq!(ticks[0].flags, Some(6));
        // bid arrastrado, ask nuevo
        assert_eq!(ticks[1].bid, 1.34640);
        assert_eq!(ticks[1].ask, 1.34720);
        assert!(!ticks[1].bid_changed && ticks[1].ask_changed);
        assert_eq!(ticks[1].flags, Some(4));
        // ask arrastrado, bid nuevo
        assert_eq!(ticks[2].bid, 1.34655);
        assert_eq!(ticks[2].ask, 1.34720);
        assert!(ticks[2].bid_changed && !ticks[2].ask_changed);
        // milisegundos de la hora servidor tal cual
        assert_eq!(ticks[1].time_ms - ticks[0].time_ms, 167);
        assert_eq!(ticks[2].time_ms - ticks[1].time_ms, 1400);
        assert!((report.spread_mediano - 0.00080).abs() < 1e-9);
        assert_eq!(report.avisos, vec!["sin avisos: el fichero es limpio"]);
    }

    #[test]
    fn primer_tick_incompleto_no_se_emite_pero_ensenna_el_arrastre() {
        let text = format!(
            "{HEADER}\
             2026.01.02\t09:00:00.000\t1.10000\t\t\t\t2\n\
             2026.01.02\t09:00:01.000\t\t1.10010\t\t\t4\n"
        );
        let (ticks, report) = parse(&text).unwrap();
        assert_eq!(report.ticks, 1);
        assert_eq!(report.skipped, 1);
        assert_eq!(report.skipped_reasons.sin_cotizacion_completa, 1);
        assert_eq!(ticks[0].bid, 1.10000);
        assert_eq!(ticks[0].ask, 1.10010);
    }

    #[test]
    fn el_informe_detecta_desorden_duplicados_bid_mayor_ask_y_fin_de_semana() {
        // 2026-01-02 es viernes; 2026-01-03, sábado.
        let text = format!(
            "{HEADER}\
             2026.01.02\t10:00:00.000\t1.10000\t1.10010\t\t\t6\n\
             2026.01.02\t10:00:00.000\t1.10000\t1.10010\t\t\t6\n\
             2026.01.02\t09:59:59.000\t1.10020\t1.10010\t\t\t6\n\
             2026.01.02\t10:00:05.000\t1.10010\t1.10010\t\t\t6\n\
             2026.01.03\t10:00:00.000\t1.10000\t1.10030\t\t\t6\n\
             fila-rota\n\
             2026.01.05\t10:00:00.000\tno-es-precio\t1.10010\t\t\t6\n"
        );
        let (ticks, report) = parse(&text).unwrap();
        assert_eq!(report.total_rows, 7);
        assert_eq!(ticks.len(), 5);
        assert_eq!(report.skipped, 2);
        assert_eq!(report.skipped_reasons.malformed_columns, 1);
        assert_eq!(report.skipped_reasons.invalid_price, 1);
        assert_eq!(report.duplicados_exactos, 1);
        assert_eq!(report.desordenados, 1);
        assert_eq!(report.bid_mayor_ask, 1);
        assert_eq!(report.spread_cero, 1);
        assert!(report.spread_min < 0.0);
        assert!((report.spread_max - 0.00030).abs() < 1e-9);
        assert_eq!(report.ticks_fin_semana, 1);
        // hueco mayor: del viernes 10:00:05 al sábado 10:00:00
        assert_eq!(report.hueco_max_ms, 86_395_000);
        assert!(report.avisos.iter().any(|a| a.contains("desordenados")));
        assert!(report.avisos.iter().any(|a| a.contains("bid mayor que ask")));
    }

    #[test]
    fn agregacion_h1_con_tickvol_solo_de_cambios_de_bid() {
        let text = format!(
            "{HEADER}\
             2026.01.02\t09:00:10.000\t1.10000\t1.10010\t\t\t6\n\
             2026.01.02\t09:20:00.000\t\t1.10050\t\t\t4\n\
             2026.01.02\t09:30:00.000\t1.10100\t\t\t\t2\n\
             2026.01.02\t09:59:59.999\t1.10050\t1.10060\t\t\t6\n\
             2026.01.02\t10:00:00.000\t1.10080\t1.10090\t\t\t6\n\
             2026.01.02\t11:15:00.000\t\t1.10100\t\t\t4\n"
        );
        let (ticks, _) = parse(&text).unwrap();
        let bars = aggregate_ticks(&ticks, "h1").unwrap();
        // La hora de las 11 solo tiene un cambio de ask: no genera vela.
        assert_eq!(bars.len(), 2);
        assert_eq!(bars[0].open, 1.10000);
        assert_eq!(bars[0].high, 1.10100);
        assert_eq!(bars[0].low, 1.10000);
        assert_eq!(bars[0].close, 1.10050);
        // tickvol: 3 cambios de bid en la hora (el de ask no cuenta)
        assert_eq!(bars[0].volume, 3.0);
        assert_eq!(bars[1].open, 1.10080);
        assert_eq!(bars[1].close, 1.10080);
        assert_eq!(bars[1].volume, 1.0);
        assert_eq!(bars[1].time - bars[0].time, 3600);
        assert_eq!(bars[0].time % 3600, 0);
    }

    #[test]
    fn agregador_en_streaming_y_timeframes_rechazados() {
        let text = format!(
            "{HEADER}\
             2026.01.02\t09:00:00.000\t1.10000\t1.10010\t\t\t6\n\
             2026.01.02\t09:04:00.000\t1.10020\t1.10030\t\t\t6\n\
             2026.01.02\t09:05:00.000\t1.10010\t1.10020\t\t\t6\n"
        );
        let (ticks, _) = parse(&text).unwrap();
        let mut agg = TickBarAggregator::new("m5").unwrap();
        let mut bars: Vec<Bar> = Vec::new();
        for t in &ticks {
            if let Some(b) = agg.push(t) {
                bars.push(b);
            }
        }
        if let Some(b) = agg.finish() {
            bars.push(b);
        }
        assert_eq!(bars.len(), 2);
        assert_eq!(bars[0].volume, 2.0);
        assert_eq!(bars[1].volume, 1.0);
        assert!(TickBarAggregator::new("w1").is_err());
        assert!(TickBarAggregator::new("tick").is_err());
        assert!(aggregate_ticks(&ticks, "h2").is_err());
    }

    #[test]
    fn rechaza_fichero_de_velas_y_fichero_sin_ticks_utiles() {
        // Export de velas H1 de MT5: cabecera OHLC, no de ticks.
        let velas = "<DATE>\t<TIME>\t<OPEN>\t<HIGH>\t<LOW>\t<CLOSE>\t<TICKVOL>\t<VOL>\t<SPREAD>\n\
                     2026.01.02\t00:00:00\t1.34640\t1.34700\t1.34600\t1.34680\t1234\t0\t8\n";
        let err = parse(velas).unwrap_err();
        assert!(err.contains("no parece un fichero de ticks de MT5"), "{err}");

        let err = parse("").unwrap_err();
        assert!(err.contains("vacío"), "{err}");

        let solo_cabecera = parse(HEADER).unwrap_err();
        assert!(solo_cabecera.contains("sin ticks útiles"), "{solo_cabecera}");
    }

    #[test]
    fn acepta_separador_punto_y_coma_con_decimales_de_coma() {
        let text = "<DATE>;<TIME>;<BID>;<ASK>;<LAST>;<VOLUME>;<FLAGS>\n\
                    2026.01.02;09:00:00.000;1,10000;1,10010;;;6\n";
        let (ticks, report) = parse(text).unwrap();
        assert_eq!(report.ticks, 1);
        assert_eq!(ticks[0].bid, 1.10000);
        assert_eq!(ticks[0].ask, 1.10010);
    }

    fn ticks_de_ejemplo() -> Vec<Tick> {
        // Incluye bid/ask arrastrados (marcas de cambio), flags y un
        // duplicado/desorden para comprobar que se conserva tal cual.
        let text = format!(
            "{HEADER}\
             2026.01.02\t00:01:00.933\t1.34640\t1.34731\t\t\t6\r\n\
             2026.01.02\t00:01:01.100\t\t1.34720\t\t\t4\r\n\
             2026.01.02\t00:01:02.500\t1.34655\t\t\t\t2\r\n\
             2026.01.02\t00:01:02.500\t1.34655\t1.34720\t\t\t6\r\n\
             2026.01.02\t00:01:01.000\t1.34650\t1.34710\t\t\t6\r\n"
        );
        parse(&text).unwrap().0
    }

    #[test]
    fn almacenamiento_roundtrip_en_streaming() {
        let ticks = ticks_de_ejemplo();
        let mut writer = TickStoreWriter::new(std::io::Cursor::new(Vec::new())).unwrap();
        for tick in &ticks {
            writer.push(tick).unwrap();
        }
        let (meta, bytes) = writer.finish().unwrap();
        assert_eq!(meta.ticks, ticks.len() as i64);
        assert_eq!(meta.date_from_ms, ticks.first().unwrap().time_ms);
        assert_eq!(meta.date_to_ms, ticks.last().unwrap().time_ms);
        assert!(bytes > 48);

        // Reconstruir los bytes: finish consume el writer, así que se
        // repite la escritura sobre un Cursor accesible.
        let mut cursor = std::io::Cursor::new(Vec::new());
        {
            let mut writer = TickStoreWriter::new(&mut cursor).unwrap();
            for tick in &ticks {
                writer.push(tick).unwrap();
            }
            writer.finish().unwrap();
        }
        let data = cursor.into_inner();
        assert_eq!(data.len() as u64, bytes);
        let mut leidos: Vec<Tick> = Vec::new();
        let meta2 = read_tick_store(std::io::Cursor::new(&data), &mut |t| leidos.push(*t)).unwrap();
        assert_eq!(meta2, meta);
        assert_eq!(leidos, ticks);
    }

    #[test]
    fn almacenamiento_rechaza_corrupto_truncado_y_otra_version() {
        let ticks = ticks_de_ejemplo();
        let mut cursor = std::io::Cursor::new(Vec::new());
        {
            let mut writer = TickStoreWriter::new(&mut cursor).unwrap();
            for tick in &ticks {
                writer.push(tick).unwrap();
            }
            writer.finish().unwrap();
        }
        let data = cursor.into_inner();

        // Un byte cambiado en el payload: el checksum del bloque lo caza
        // antes de emitir ningún tick de ese bloque.
        let mut corrupto = data.clone();
        let pos = corrupto.len() - 20;
        corrupto[pos] ^= 0xff;
        let mut emitidos = 0;
        let err = read_tick_store(std::io::Cursor::new(&corrupto), &mut |_| emitidos += 1)
            .unwrap_err();
        assert!(err.contains("corrupto"), "{err}");
        assert_eq!(emitidos, 0);

        // Truncado sin tráiler.
        let err = read_tick_store(std::io::Cursor::new(&data[..data.len() - 10]), &mut |_| {})
            .unwrap_err();
        assert!(err.contains("corrupto o incompleto"), "{err}");

        // Otra versión.
        let mut otra_version = data.clone();
        otra_version[4] = 99;
        let err = read_tick_store(std::io::Cursor::new(&otra_version), &mut |_| {}).unwrap_err();
        assert!(err.contains("versión"), "{err}");

        // Sin finalizar (importación interrumpida).
        let mut sin_finalizar = data.clone();
        sin_finalizar[36] = 0;
        let err = read_tick_store(std::io::Cursor::new(&sin_finalizar), &mut |_| {}).unwrap_err();
        assert!(err.contains("incompleto"), "{err}");

        // No es un .sqt.
        let err = read_tick_store(std::io::Cursor::new(b"hola".to_vec()), &mut |_| {}).unwrap_err();
        assert!(err.contains("corrupto o incompleto") || err.contains("no es un fichero"), "{err}");
    }
}
