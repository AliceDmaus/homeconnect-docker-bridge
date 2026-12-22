//! Consumption per run: when a programme starts and ends, what it was, how much energy it took and
//! what that cost.
//!
//! Appliances report energy and water only as a forecast or not at all, so the energy comes from a
//! meter Home Assistant already has (a metering plug's `…_energy` sensor, in kWh or Wh), read at the
//! start and the end of a run; the price per kWh from a Home Assistant entity (an `input_number`,
//! or a tariff sensor). Which meter belongs to which appliance, and where the price is, is
//! [`ConsumptionSettings`].
//!
//! A run opens when the operation state turns `Run` and closes on `Finished` (finished) or on
//! `Ready`, `Inactive`, `Aborting` or `Error` (aborted). `Pause`, `DelayedStart` and
//! `ActionRequired` keep it open. Opening and closing happen at once, as the state arrives; the
//! meter, the price and a washer's dosing are read afterwards and filled in, so a slow Home
//! Assistant never makes the tracker miss a state. When the tracker falls behind the bus anyway it
//! reconciles every appliance with the state the shadow holds.
//!
//! Detergent and softener are the difference of the washer's lifetime totals between start and end,
//! not its "last programme" figure, which an aborted run leaves at the previous run's amount.
//!
//! Kept in `runs.json` beside the configuration file, the newest [`MAX_RUNS`] per appliance.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::types::{ConsumptionSettings, Run};

/// Overrides the stored price per kWh: `0.2735` or `0,2735`, in the currency's main unit.
pub const PRICE_ENV: &str = "HCDB_PRICE_PER_KWH";

/// A price as an operator writes it: a decimal comma or point, surrounding spaces and a trailing
/// currency sign allowed (`0,2735`, `0.2735 €`). `None` for anything else or a negative price.
#[must_use]
pub fn parse_price(text: &str) -> Option<f64> {
    let cleaned: String = text
        .trim()
        .trim_end_matches(['€', '$'])
        .trim()
        .replace(',', ".");
    let price: f64 = cleaned.parse().ok()?;
    (price.is_finite() && price >= 0.0).then_some(price)
}

/// A price entity's value in the main unit: `ct/kWh` is divided by 100.
#[must_use]
pub fn price_in_main_unit(value: f64, unit: Option<&str>) -> f64 {
    let cents = unit.is_some_and(|unit| {
        let unit = unit.trim().to_ascii_lowercase();
        unit.starts_with("ct") || unit.starts_with("cent")
    });
    if cents { value / 100.0 } else { value }
}

/// How many finished runs are kept per appliance.
pub const MAX_RUNS: usize = 200;

/// A run that has started and not yet ended.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpenRun {
    /// When it started, milliseconds since the Unix epoch.
    pub started_ms: u64,
    /// The programme's key, when the appliance had reported it.
    pub program: Option<String>,
    /// The meter's reading at the start, in kWh; filled in once read.
    #[serde(default)]
    pub meter_start: Option<f64>,
    /// A washer's lifetime detergent total at the start, in ml.
    #[serde(default)]
    pub detergent_start: Option<f64>,
    /// A washer's lifetime softener total at the start, in ml.
    #[serde(default)]
    pub softener_start: Option<f64>,
}

/// What is still to be filled in about a run that has ended.
#[derive(Debug, Clone, PartialEq)]
struct Closing {
    meter_start: Option<f64>,
    meter_end: Option<f64>,
    price: Option<f64>,
    detergent_start: Option<f64>,
    softener_start: Option<f64>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct RunFile {
    #[serde(default)]
    settings: ConsumptionSettings,
    #[serde(default)]
    open: BTreeMap<String, OpenRun>,
    #[serde(default)]
    runs: BTreeMap<String, Vec<Run>>,
}

/// What a new operation state means for a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    /// A run starts now.
    Opens,
    /// The open run ends; `true` when it finished rather than being aborted.
    Closes { finished: bool },
    /// Nothing changes.
    Nothing,
}

/// What `state` means while a run is (`open`) or is not open. The state may come as its short
/// name or its full enum key.
#[must_use]
pub fn transition(state: &str, open: bool) -> Transition {
    let state = state.rsplit('.').next().unwrap_or(state);
    match (state, open) {
        ("Run", false) => Transition::Opens,
        ("Finished", true) => Transition::Closes { finished: true },
        ("Ready" | "Inactive" | "Aborting" | "Error", true) => {
            Transition::Closes { finished: false }
        }
        _ => Transition::Nothing,
    }
}

/// The consumption settings and every appliance's runs.
#[derive(Debug)]
pub struct RunStore {
    path: Option<PathBuf>,
    file: Mutex<RunFile>,
    /// Runs that have ended and still wait for a reading, by appliance and start: a second run can
    /// end while the first still waits for its dosing. Not persisted: a restart
    /// in those few seconds leaves the run without energy, which is better than a wrong one.
    closing: Mutex<BTreeMap<(String, u64), Closing>>,
}

impl RunStore {
    /// A store kept only in memory (tests, and a daemon without a data directory).
    #[must_use]
    pub fn in_memory() -> Self {
        Self {
            path: None,
            file: Mutex::new(RunFile::default()),
            closing: Mutex::new(BTreeMap::new()),
        }
    }

    /// The store kept in `path`, read now; a missing or unreadable file starts empty.
    #[must_use]
    pub fn at(path: PathBuf) -> Self {
        let file = std::fs::read(&path).map_or_else(
            |_| RunFile::default(),
            |bytes| {
                serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                    tracing::warn!(%error, "runs file is not readable; starting without history");
                    RunFile::default()
                })
            },
        );
        Self {
            path: Some(path),
            file: Mutex::new(file),
            closing: Mutex::new(BTreeMap::new()),
        }
    }

    /// The runs file that sits beside a configuration file.
    #[must_use]
    pub fn beside(config_file: &Path) -> PathBuf {
        config_file
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("runs.json")
    }

    /// The meters and the price, with the price `HCDB_PRICE_PER_KWH` sets.
    #[must_use]
    pub fn settings(&self) -> ConsumptionSettings {
        let mut settings = self.file.lock().settings.clone();
        settings.price_from_env = std::env::var(PRICE_ENV)
            .ok()
            .filter(|text| parse_price(text).is_some());
        settings
    }

    /// The fixed price per kWh: the environment's, else the stored one.
    #[must_use]
    pub fn fixed_price(&self) -> Option<f64> {
        let settings = self.settings();
        settings
            .price_from_env
            .or(settings.price_per_kwh)
            .as_deref()
            .and_then(parse_price)
    }

    /// Replaces the meters and the price entity.
    ///
    /// # Errors
    ///
    /// When the file cannot be written.
    pub fn set_settings(&self, settings: ConsumptionSettings) -> std::io::Result<()> {
        let mut file = self.file.lock();
        file.settings = settings;
        let written = self.persist(&file);
        drop(file);
        written
    }

    /// An appliance's runs, newest first.
    #[must_use]
    pub fn runs(&self, slug: &str) -> Vec<Run> {
        let mut runs = self.file.lock().runs.get(slug).cloned().unwrap_or_default();
        runs.reverse();
        runs
    }

    /// Removes the recorded run that started at `started_ms`. `false` when there is none.
    ///
    /// # Errors
    ///
    /// The file could not be written; the run is gone from memory all the same.
    pub fn remove(&self, slug: &str, started_ms: u64) -> std::io::Result<bool> {
        let mut file = self.file.lock();
        let Some(list) = file.runs.get_mut(slug) else {
            return Ok(false);
        };
        let before = list.len();
        list.retain(|run| run.started_ms != started_ms);
        if list.len() == before {
            return Ok(false);
        }
        let saved = self.persist(&file);
        drop(file);
        saved.map(|()| true)
    }

    /// Whether a run is open on this appliance.
    #[must_use]
    pub fn is_open(&self, slug: &str) -> bool {
        self.file.lock().open.contains_key(slug)
    }

    /// Opens a run.
    pub fn open(&self, slug: &str, run: OpenRun) {
        let mut file = self.file.lock();
        file.open.insert(slug.to_owned(), run);
        self.persist_logged(&file);
        drop(file);
    }

    /// Records the meter's reading at the start of the run that started at `started_ms`, whether
    /// it is still open or has ended meanwhile.
    pub fn set_meter_start(&self, slug: &str, started_ms: u64, reading: Option<f64>) {
        let mut file = self.file.lock();
        if let Some(open) = file
            .open
            .get_mut(slug)
            .filter(|open| open.started_ms == started_ms)
        {
            open.meter_start = reading;
            self.persist_logged(&file);
        }
        drop(file);
        let mut closing = self.closing.lock();
        if let Some(entry) = closing.get_mut(&(slug.to_owned(), started_ms)) {
            entry.meter_start = reading;
        }
        drop(closing);
        self.settle_energy(slug, started_ms);
    }

    /// Closes the open run and returns it as stored, energy and dosing still to come; `None` when
    /// none was open.
    pub fn close(&self, slug: &str, end: RunEnd) -> Option<Run> {
        let mut file = self.file.lock();
        let open = file.open.remove(slug)?;
        let run = Run {
            started_ms: open.started_ms,
            ended_ms: end.at_ms,
            program: open.program.or(end.program),
            finished: end.finished,
            energy_kwh: None,
            cost: None,
            detergent_ml: None,
            softener_ml: None,
        };
        let list = file.runs.entry(slug.to_owned()).or_default();
        list.push(run.clone());
        if list.len() > MAX_RUNS {
            let excess = list.len() - MAX_RUNS;
            list.drain(..excess);
        }
        self.persist_logged(&file);
        drop(file);
        self.closing.lock().insert(
            (slug.to_owned(), open.started_ms),
            Closing {
                meter_start: open.meter_start,
                meter_end: None,
                price: None,
                detergent_start: open.detergent_start,
                softener_start: open.softener_start,
            },
        );
        Some(run)
    }

    /// Records the meter's reading and the price at the end of the run that started at
    /// `started_ms`.
    pub fn set_meter_end(
        &self,
        slug: &str,
        started_ms: u64,
        reading: Option<f64>,
        price: Option<f64>,
    ) {
        let mut closing = self.closing.lock();
        if let Some(entry) = closing.get_mut(&(slug.to_owned(), started_ms)) {
            entry.meter_end = reading;
            entry.price = price;
        }
        drop(closing);
        self.settle_energy(slug, started_ms);
    }

    /// Sets the run's energy and cost once both meter readings are known.
    fn settle_energy(&self, slug: &str, started_ms: u64) {
        let key = (slug.to_owned(), started_ms);
        let closing = self.closing.lock().get(&key).cloned();
        let Some(entry) = closing else {
            return;
        };
        let energy_kwh = match (entry.meter_start, entry.meter_end) {
            (Some(start), Some(stop)) if stop >= start => Some(round(stop - start, 3)),
            _ => return,
        };
        self.update_run(slug, started_ms, |run| {
            run.energy_kwh = energy_kwh;
            run.cost = energy_kwh
                .zip(entry.price)
                .map(|(kwh, price)| round(kwh * price, 2));
        });
    }

    /// Sets what a washer dosed during the run that started at `started_ms`, from its lifetime
    /// totals now, and forgets the run's pending readings.
    pub fn settle_dosing(
        &self,
        slug: &str,
        started_ms: u64,
        detergent_total: Option<f64>,
        softener_total: Option<f64>,
    ) {
        let closing = self.closing.lock().remove(&(slug.to_owned(), started_ms));
        let Some(entry) = closing else {
            return;
        };
        let dosed = |start: Option<f64>, end: Option<f64>| match (start, end) {
            (Some(start), Some(end)) if end > start => Some(round(end - start, 1)),
            _ => None,
        };
        let detergent = dosed(entry.detergent_start, detergent_total);
        let softener = dosed(entry.softener_start, softener_total);
        self.update_run(slug, started_ms, |run| {
            run.detergent_ml = detergent;
            run.softener_ml = softener;
        });
    }

    fn update_run(&self, slug: &str, started_ms: u64, change: impl FnOnce(&mut Run)) {
        let mut file = self.file.lock();
        let Some(run) = file.runs.get_mut(slug).and_then(|list| {
            list.iter_mut()
                .rev()
                .find(|run| run.started_ms == started_ms)
        }) else {
            return;
        };
        change(run);
        self.persist_logged(&file);
        drop(file);
    }

    fn persist_logged(&self, file: &RunFile) {
        if let Err(error) = self.persist(file) {
            tracing::warn!(%error, "runs could not be saved");
        }
    }

    fn persist(&self, file: &RunFile) -> std::io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let bytes = serde_json::to_vec_pretty(file).map_err(std::io::Error::other)?;
        let staged = path.with_extension("json.tmp");
        std::fs::write(&staged, bytes)?;
        std::fs::rename(&staged, path)
    }
}

/// How a run ended: when, whether it finished, and its programme if the start did not know it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunEnd {
    /// When it ended, milliseconds since the Unix epoch.
    pub at_ms: u64,
    /// `true` when it finished rather than being aborted.
    pub finished: bool,
    /// The programme, for a run whose start did not know it yet.
    pub program: Option<String>,
}

/// `value` rounded to `places` decimals.
fn round(value: f64, places: i32) -> f64 {
    let scale = 10_f64.powi(places);
    (value * scale).round() / scale
}

// ---------------------------------------------------------------------------------------------
// The tracker: follows every appliance's operation state on the trace bus.
// ---------------------------------------------------------------------------------------------

/// The operation state's key, the same on every Home Connect appliance.
const OPERATION_STATE: &str = "BSH.Common.Status.OperationState";

/// How long after a run ends a washer has reported what it dosed.
const DOSING_DELAY: std::time::Duration = std::time::Duration::from_secs(90);

/// Starts the tracker. It runs for the daemon's life and never writes to an appliance.
#[must_use]
pub fn spawn_tracker(state: crate::state::AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut events = state.bus().subscribe();
        loop {
            match events.recv().await {
                Ok(event) => on_event(&state, &event),
                // The bus lapped the tracker: a state change may be among the lost events.
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => reconcile(&state),
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
            }
        }
    })
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// The value the appliance holds now for the feature whose key ends with `suffix`.
fn current(state: &crate::state::AppState, slug: &str, suffix: &str) -> Option<String> {
    let entry = state.devices().entry(slug)?;
    let shadow = state.shadows().shadow(slug);
    entry
        .entity_descriptors(shadow.as_deref())
        .into_iter()
        .find(|entity| {
            entity
                .feature_key
                .as_deref()
                .is_some_and(|key| key.ends_with(suffix))
        })?
        .value
        .filter(|value| !value.is_empty() && value != "0")
}

/// A number the appliance holds now, such as a lifetime detergent total.
fn current_number(state: &crate::state::AppState, slug: &str, suffix: &str) -> Option<f64> {
    current(state, slug, suffix).and_then(|value| value.parse().ok())
}

/// A Home Assistant entity's number, `None` when it cannot be read (logged).
async fn read_number(entity: Option<String>) -> Option<crate::hassio::NumericState> {
    let entity = entity?;
    match crate::hassio::fetch_numeric_state(&entity).await {
        Ok(state) => Some(state),
        Err(error) => {
            tracing::debug!(%entity, %error, "consumption: entity not readable");
            None
        }
    }
}

/// The appliance's meter reading in kWh.
async fn read_meter(state: &crate::state::AppState, slug: &str) -> Option<f64> {
    let reading = read_number(state.runs().settings().meters.get(slug).cloned()).await?;
    let wh = reading
        .unit
        .as_deref()
        .is_some_and(|unit| unit.eq_ignore_ascii_case("wh"));
    Some(if wh {
        reading.value / 1000.0
    } else {
        reading.value
    })
}

/// The price per kWh now: the price entity when it reads, else the fixed price.
async fn read_price(state: &crate::state::AppState) -> Option<f64> {
    read_number(state.runs().settings().price_entity)
        .await
        .map(|price| price_in_main_unit(price.value, price.unit.as_deref()))
        .or_else(|| state.runs().fixed_price())
}

fn on_event(state: &crate::state::AppState, event: &hc_core::trace::TraceEvent) {
    if event.target != crate::live_transport::VALUE_TARGET {
        return;
    }
    let field = |name: &str| event.fields.get(name).map(String::as_str);
    let (Some(slug), Some(uid), Some(value)) = (
        field(crate::types::VALUE_DEVICE_FIELD),
        field(crate::types::VALUE_UID_FIELD),
        field(crate::types::VALUE_FIELD),
    ) else {
        return;
    };
    let is_operation = state.devices().entry(slug).is_some_and(|entry| {
        entry
            .model
            .entity_by_key(OPERATION_STATE)
            .is_some_and(|entity| uid == entity.uid.to_string())
    });
    if is_operation {
        apply(state, slug, value);
    }
}

/// Brings every appliance's run in line with the operation state its shadow holds, after the
/// tracker missed events.
fn reconcile(state: &crate::state::AppState) {
    for summary in state.devices().summaries() {
        if let Some(value) = current(state, &summary.slug, "Status.OperationState") {
            apply(state, &summary.slug, &value);
        }
    }
}

/// Opens or closes a run at once; the readings follow in a task of their own.
fn apply(state: &crate::state::AppState, slug: &str, value: &str) {
    let runs = state.runs();
    match transition(value, runs.is_open(slug)) {
        Transition::Nothing => {}
        Transition::Opens => {
            let started_ms = now_ms();
            runs.open(
                slug,
                OpenRun {
                    started_ms,
                    program: current(state, slug, "Root.ActiveProgram"),
                    meter_start: None,
                    detergent_start: current_number(state, slug, "Detergent.All.Consumed"),
                    softener_start: current_number(state, slug, "Softener.All.Consumed"),
                },
            );
            tracing::info!(device = slug, "consumption: run started");
            tokio::spawn(read_start(state.clone(), slug.to_owned(), started_ms));
        }
        Transition::Closes { finished } => {
            let closed = runs.close(
                slug,
                RunEnd {
                    at_ms: now_ms(),
                    finished,
                    program: current(state, slug, "Root.ActiveProgram"),
                },
            );
            tracing::info!(device = slug, finished, "consumption: run ended");
            if let Some(run) = closed {
                tokio::spawn(read_end(state.clone(), slug.to_owned(), run.started_ms));
            }
        }
    }
}

async fn read_start(state: crate::state::AppState, slug: String, started_ms: u64) {
    let reading = read_meter(&state, &slug).await;
    state.runs().set_meter_start(&slug, started_ms, reading);
}

async fn read_end(state: crate::state::AppState, slug: String, started_ms: u64) {
    let reading = read_meter(&state, &slug).await;
    let price = read_price(&state).await;
    state
        .runs()
        .set_meter_end(&slug, started_ms, reading, price);
    // A washer reports what it dosed shortly after the end.
    tokio::time::sleep(DOSING_DELAY).await;
    state.runs().settle_dosing(
        &slug,
        started_ms,
        current_number(&state, &slug, "Detergent.All.Consumed"),
        current_number(&state, &slug, "Softener.All.Consumed"),
    );
}

#[cfg(test)]
mod tests {
    use super::{OpenRun, RunEnd, RunStore, Transition, transition};

    fn open(store: &RunStore, slug: &str, started_ms: u64) {
        store.open(
            slug,
            OpenRun {
                started_ms,
                program: Some("Cotton".to_owned()),
                meter_start: None,
                detergent_start: Some(899.0),
                softener_start: None,
            },
        );
    }

    fn end(at_ms: u64, finished: bool) -> RunEnd {
        RunEnd {
            at_ms,
            finished,
            program: None,
        }
    }

    #[test]
    fn a_price_is_read_with_a_comma_or_a_point() {
        assert_eq!(super::parse_price("0,2735"), Some(0.2735));
        assert_eq!(super::parse_price(" 0.2735 € "), Some(0.2735));
        assert_eq!(super::parse_price("-1"), None);
        assert_eq!(super::parse_price("cheap"), None);
        assert!((super::price_in_main_unit(27.35, Some("ct/kWh")) - 0.2735).abs() < 1e-9);
        assert!((super::price_in_main_unit(0.2735, Some("EUR/kWh")) - 0.2735).abs() < 1e-9);
    }

    #[test]
    fn a_run_opens_on_run_and_closes_on_finished_or_an_abort() {
        assert_eq!(transition("Run", false), Transition::Opens);
        assert_eq!(
            transition("BSH.Common.EnumType.OperationState.Run", false),
            Transition::Opens
        );
        assert_eq!(transition("Run", true), Transition::Nothing);
        assert_eq!(transition("Pause", true), Transition::Nothing);
        assert_eq!(
            transition("Finished", true),
            Transition::Closes { finished: true }
        );
        assert_eq!(
            transition("Ready", true),
            Transition::Closes { finished: false }
        );
        assert_eq!(transition("Ready", false), Transition::Nothing);
    }

    #[test]
    fn energy_cost_and_dosing_are_filled_in_after_the_end() {
        let store = RunStore::in_memory();
        open(&store, "washer", 1_000);
        store.set_meter_start("washer", 1_000, Some(188.870));
        let run = store.close("washer", end(9_000, true)).expect("closed");
        assert_eq!(run.energy_kwh, None, "the end reading is not in yet");
        store.set_meter_end("washer", 1_000, Some(190.120), Some(0.2735));
        store.settle_dosing("washer", 1_000, Some(969.0), None);
        let runs = store.runs("washer");
        let stored = runs.first().expect("one run");
        assert_eq!(stored.energy_kwh, Some(1.25));
        assert_eq!(stored.cost, Some(0.34));
        assert_eq!(stored.detergent_ml, Some(70.0));
        assert_eq!(stored.softener_ml, None);
    }

    #[test]
    fn two_runs_that_end_close_together_both_get_their_readings() {
        let store = RunStore::in_memory();
        for (started, meter) in [(1, 10.0), (3, 11.0)] {
            open(&store, "washer", started);
            store.set_meter_start("washer", started, Some(meter));
            store
                .close("washer", end(started + 1, false))
                .expect("closed");
        }
        store.set_meter_end("washer", 1, Some(10.5), None);
        store.settle_dosing("washer", 1, Some(969.0), None);
        store.set_meter_end("washer", 3, Some(11.2), None);
        store.settle_dosing("washer", 3, Some(979.0), None);
        let readings: Vec<_> = store
            .runs("washer")
            .iter()
            .map(|run| (run.energy_kwh, run.detergent_ml))
            .collect();
        assert_eq!(readings, [(Some(0.2), Some(80.0)), (Some(0.5), Some(70.0))]);
    }

    #[test]
    fn a_run_can_be_removed_alone() {
        let store = RunStore::in_memory();
        for started in [1, 2] {
            open(&store, "washer", started);
            store
                .close("washer", end(started + 1, true))
                .expect("closed");
        }
        assert!(store.remove("washer", 1).expect("removed"));
        let left: Vec<_> = store
            .runs("washer")
            .iter()
            .map(|run| run.started_ms)
            .collect();
        assert_eq!(left, [2]);
        assert!(!store.remove("washer", 1).expect("nothing to remove"));
        assert!(!store.remove("dryer", 2).expect("no such appliance"));
    }

    #[test]
    fn a_start_reading_that_arrives_after_the_end_still_counts() {
        let store = RunStore::in_memory();
        open(&store, "washer", 5);
        store.close("washer", end(6, true)).expect("closed");
        store.set_meter_end("washer", 5, Some(10.5), None);
        store.set_meter_start("washer", 5, Some(10.0));
        assert_eq!(
            store.runs("washer").first().and_then(|run| run.energy_kwh),
            Some(0.5)
        );
    }

    #[test]
    fn an_aborted_run_that_dosed_nothing_gets_no_dosing() {
        let store = RunStore::in_memory();
        open(&store, "washer", 1);
        store.close("washer", end(2, false)).expect("closed");
        // The lifetime total did not move: nothing was dosed in this run.
        store.settle_dosing("washer", 1, Some(899.0), None);
        let runs = store.runs("washer");
        let stored = runs.first().expect("one run");
        assert_eq!(stored.detergent_ml, None);
        assert!(!stored.finished);
    }
}
